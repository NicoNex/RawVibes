package com.niconex.rawvibes

import android.content.pm.ActivityInfo
import android.os.Build
import android.view.Display
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemGestures
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonElement
import java.util.function.Consumer
import kotlin.math.abs
import kotlin.math.log2
import kotlin.math.roundToInt

/** The tool open on a phone: its sliders and the one a drag on the photo moves (Snapseed's gesture). */
class Adjuster(val params: List<Param>, val index: Int, val select: (Int) -> Unit)

/**
 * The photo as graded (`PhotoCanvas.swift`): pinch to zoom, two fingers or one (zoomed) to pan, double tap for 100%, tap to
 * pick a grey. With a tool open, one finger across the photo moves its slider and up or down picks another. The editor works
 * in "engine pixels", the screen's times `scale`: under 1, the phone renders a lighter preview than its screen.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun PhotoCanvas(scale: Float, adjuster: Adjuster?, modifier: Modifier = Modifier, masking: Boolean = false) {
    val density = LocalDensity.current
    val canvas = Engine.s("canvas").string
    val lab by remember { derivedStateOf { Section.current() == Section.Lab } }
    // The frames, the crop and the zoom are read where they are drawn or used: a new frame redraws, it does not recompose.
    val photo = Engine.frame("photo")
    val base = Engine.frame("base")
    HdrWindow()
    val cropping by remember { derivedStateOf { Engine.s("crop")["editing"].bool } }
    // The crop's handles keep off the screen's edges, where a drag is the system's Back: it leaves an app only 200 dp of each.
    val edge = WindowInsets.systemGestures.run { maxOf(getLeft(density, LayoutDirection.Ltr), getRight(density, LayoutDirection.Ltr)) }
    val margin = with(density) { if (cropping) maxOf(12.dp.toPx(), edge + 4.dp.toPx()) else 12.dp.toPx() }
    var size by remember { mutableStateOf(IntSize.Zero) }
    // The value a drag on the photo is moving, shown large over it while the finger is down.
    val hud = remember { mutableStateOf<String?>(null) }
    var level by remember { mutableStateOf<Pair<Offset, Offset>?>(null) }
    val haptics = LocalHapticFeedback.current
    val slop = LocalViewConfiguration.current.touchSlop
    val adjust by rememberUpdatedState(adjuster)
    val drawing by rememberUpdatedState(masking)
    // Where the finger draws a mask: the brush's ring follows it.
    var pointer by remember { mutableStateOf<Offset?>(null) }

    LaunchedEffect(size, scale, margin) {
        if (size.width > 2 * margin && size.height > 2 * margin) {
            Engine.cmd("canvasSize", "w" to (size.width - 2 * margin) * scale, "h" to (size.height - 2 * margin) * scale, "past" to 0)
        }
    }

    /** A rectangle of the editor (engine pixels, from the picture area's corner) on the screen. */
    fun place(r: List<Double>): Rect? = if (r.size == 4) {
        Rect(Offset(margin + r[0].toFloat() / scale, margin + r[1].toFloat() / scale), Size(r[2].toFloat() / scale, r[3].toFloat() / scale))
    } else null

    val shown by remember(scale, margin) {
        derivedStateOf { place(Engine.s("photoRect").doubles) ?: photo.value?.let { fit(it, size, margin) } }
    }

    Box(
        modifier
            .onSizeChanged { size = it }
            // And a finger a little outside a handle is still the crop's.
            .then(if (cropping) Modifier.systemGestureExclusion() else Modifier),
    ) {
    // The photo and its gestures under the overlays, their sibling: a tap on the scope is the scope's, not the photo's.
    Box(
        Modifier
            .fillMaxSize()
            .pointerInput(scale, margin) {
                // What a gesture cut short by a new margin (the crop closed under the finger) left behind.
                level = null
                hud.value = null
                pointer = null
                var lastTap = 0L
                var lastTapAt = Offset.Zero
                fun px(p: Offset) = arrayOf("x" to (p.x - margin) * scale, "y" to (p.y - margin) * scale)
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    // The photo is not there to be touched.
                    if (lab) return@awaitEachGesture
                    val start = down.position
                    var last = start
                    var travelled = 0f
                    var pinched = false
                    // What one finger does, decided once it has moved past the slop.
                    var mode: String? = null
                    val box = shown
                    val crop = Engine.s("crop")
                    val levelling = crop["editing"].bool && crop["levelling"].bool
                    if (crop["editing"].bool && !levelling && box != null) {
                        Engine.cmd("cropPress", "x" to (start.x - box.left) / box.width, "y" to (start.y - box.top) / box.height,
                            "tx" to 24.dp.toPx() / box.width, "ty" to 24.dp.toPx() / box.height)
                        mode = "crop"
                    }
                    // A mask's shape is drawn, moved or painted with one finger; two still zoom and pan.
                    if (mode == null && drawing && !Engine.s("masks")["canvas"].isNull) mode = "mask"
                    var held = false
                    fun maskAt(name: String, at: Offset, tol: Float) = Engine.cmd(name, *px(at), "tol" to tol * scale, "erase" to false)
                    val a = adjust
                    var from = a?.params?.getOrNull(a.index)?.current() ?: 0.0
                    var index = a?.index ?: 0
                    var steps = 0
                    do {
                        val ev = awaitPointerEvent()
                        val pressed = ev.changes.filter { it.pressed }
                        if (pressed.size >= 2) {
                            if (!pinched) {
                                hud.value = null
                                pinched = true
                                // A stroke already begun ends where it got to.
                                if (held) maskAt("maskRelease", last, 4.dp.toPx())
                                held = false
                                pointer = null
                            }
                            val z = ev.calculateZoom()
                            val c = ev.calculateCentroid()
                            val pan = ev.calculatePan()
                            if (abs(z - 1) > 0.002f) Engine.cmd("zoom", "cmd" to "scroll", "dy" to -2 * log2(z), *px(c))
                            if (pan != Offset.Zero) Engine.cmd("zoom", "cmd" to "pan", "dx" to pan.x * scale, "dy" to pan.y * scale, "button" to 1)
                            ev.changes.forEach { it.consume() }
                        } else if (pressed.size == 1 && !pinched) {
                            val p = pressed[0].position
                            val d = p - last
                            // A side or a corner of the crop, held.
                            if (mode == "crop" && travelled == 0f && d != Offset.Zero) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                            travelled += abs(d.x) + abs(d.y)
                            if (mode == null && travelled > slop) {
                                val all = p - start
                                mode = when {
                                    levelling -> "level"
                                    a != null && a.params.isNotEmpty() && !Engine.s("zoomed").bool -> if (abs(all.x) >= abs(all.y)) "adjust" else "select"
                                    else -> "pan"
                                }
                            }
                            when (mode) {
                                "mask" -> {
                                    pointer = p
                                    // Not at the touch: it may be the first finger of a pinch, which would leave a dab.
                                    if (!held && travelled > 4.dp.toPx()) {
                                        maskAt("maskPress", start, 12.dp.toPx())
                                        held = true
                                        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                                    }
                                    if (held) Engine.cmd("maskMove", *px(p), "snap" to false)
                                }
                                "crop" -> if (box != null) Engine.cmd("cropDrag", "dx" to (p.x - start.x) / box.width, "dy" to (p.y - start.y) / box.height)
                                "level" -> level = start to p
                                "pan" -> Engine.cmd("zoom", "cmd" to "pan", "dx" to d.x * scale, "dy" to d.y * scale, "button" to 1)
                                "adjust" -> a?.params?.getOrNull(index)?.let { prm ->
                                    // The photo's width is the slider's whole range.
                                    val v = prm.snap(from + (p.x - start.x) / size.width * (prm.max - prm.min))
                                    val was = prm.current()
                                    if (v != was) {
                                        haptics.slide(prm, was, v)
                                        prm.send(v)
                                    }
                                    hud.value = "${prm.label}  ${prm.text(v)}"
                                }
                                "select" -> if (a != null) {
                                    val step = ((p.y - start.y) / 48.dp.toPx()).roundToInt()
                                    if (step != steps) {
                                        steps = step
                                        index = (a.index + step).coerceIn(0, a.params.lastIndex)
                                        a.select(index)
                                        from = a.params[index].current()
                                        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                                    }
                                    hud.value = a.params.mapIndexed { i, q -> if (i == index) "▸ ${q.label}" else q.label }.joinToString("\n")
                                }
                            }
                            last = p
                            pressed[0].consume()
                        }
                    } while (ev.changes.any { it.pressed })
                    hud.value = null
                    if (mode == "mask" && !pinched) {
                        // A tap is a press and a release: a colour picked, a point placed.
                        if (!held) maskAt("maskPress", start, 12.dp.toPx())
                        maskAt("maskRelease", last, 4.dp.toPx())
                    }
                    pointer = null
                    level?.let { (s, e) ->
                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                        Engine.cmd("cropLevel", "dx" to e.x - s.x, "dy" to e.y - s.y)
                    }
                    level = null
                    if (!pinched && mode == null) {
                        val now = System.currentTimeMillis()
                        if (now - lastTap < 300 && (start - lastTapAt).getDistance() < 48.dp.toPx()) {
                            haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
                            Engine.cmd("zoom", "cmd" to "toggle", *px(start))
                            lastTap = 0
                        } else {
                            Engine.cmd("canvasClick", *px(start))
                            lastTap = now
                            lastTapAt = start
                        }
                    }
                }
            },
    ) {
        when {
            // LUT Lab: the combined LUT on the photo, or what the Lab is for.
            lab -> LabPreview()
            canvas == "image" -> Canvas(Modifier.fillMaxSize()) {
                clipRect(margin, margin, this.size.width - margin, this.size.height - margin) {
                    place(Engine.s("baseRect").doubles)?.let { r -> base.value?.let { draw(it, r) } }
                    shown?.let { r -> photo.value?.let { draw(it, r) } }
                }
                val crop = Engine.s("crop")
                if (crop["editing"].bool) shown?.let { drawCrop(crop, it) }
                level?.let { (s, e) -> drawLine(Color.White, s, e, 2.dp.toPx()) }
                // Kept to the picture area: a gradient's lines run on past the photo.
                if (masking) clipRect(margin, margin, this.size.width - margin, this.size.height - margin) {
                    drawMasks(Engine.s("masks"), pointer, 1f / scale) { q -> Offset(margin + (q[0].double ?: 0.0).toFloat() / scale, margin + (q[1].double ?: 0.0).toFloat() / scale) }
                }
            }
            canvas == "loading" -> LoadingIndicator(Modifier.align(Alignment.Center))
        }
    }
        Hud(hud, Modifier.align(Alignment.TopCenter).padding(top = 20.dp))
        if (canvas == "image" && !lab) {
            // Not over the crop: it would cover its corner and take the finger.
            if (!cropping) ScopeOverlay(Modifier.align(Alignment.TopEnd).padding(16.dp), size)
            ClippingLegend(Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp))
        }
    }
}

/** Whether this screen can show highlights brighter than white (Android 14): on another the system keeps the window SDR. */
@Composable
fun hdrScreen(): Boolean =
    Build.VERSION.SDK_INT >= 34 && LocalView.current.display?.isHdrSdrRatioAvailable == true && LocalConfiguration.current.isScreenWideColorGamut

/** How many times brighter than white the screen goes at this moment: less in the sun or with the battery saver on. */
@Composable
fun hdrRatio(): Float {
    val display = LocalView.current.display
    var ratio by remember(display) { mutableFloatStateOf(1f) }
    if (Build.VERSION.SDK_INT >= 34 && display?.isHdrSdrRatioAvailable == true) DisposableEffect(display) {
        val heard = Consumer<Display> { ratio = it.hdrSdrRatio }
        ratio = display.hdrSdrRatio
        display.registerHdrSdrRatioChangedListener(Runnable::run, heard)
        onDispose { display.unregisterHdrSdrRatioChangedListener(heard) }
    }
    return ratio
}

/** The window shows HDR while the HDR preview is on, and the editor sends the photo's gains for it. */
@Composable
private fun HdrWindow() {
    val can = hdrScreen()
    val on = can && Engine.s("hdrPreview").bool
    val window = LocalActivity.current?.window
    LaunchedEffect(can) { if (can) Engine.cmd("hdrWhite", "hdr" to true, "v" to 1, "pq" to false) }
    DisposableEffect(on, window) {
        if (on) window?.colorMode = ActivityInfo.COLOR_MODE_HDR
        onDispose { if (on) window?.colorMode = ActivityInfo.COLOR_MODE_DEFAULT }
    }
    // No more than the photo uses: the more the screen gives, the more it may dim what is around the photo.
    val peak by remember { derivedStateOf { Engine.hdrPeak() } }
    LaunchedEffect(on, peak, window) { if (on && Build.VERSION.SDK_INT >= 35) window?.desiredHdrHeadroom = peak }
}

/** The value a drag on the photo moves, over it: its own scope, as it changes with every move of the finger. */
@Composable
private fun Hud(text: androidx.compose.runtime.State<String?>, modifier: Modifier) {
    AnimatedVisibility(text.value != null, modifier, enter = fadeIn(), exit = fadeOut()) {
        Surface(shape = RoundedCornerShape(20.dp), color = MaterialTheme.colorScheme.inverseSurface.copy(alpha = 0.88f)) {
            Text(
                text.value ?: "",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.inverseOnSurface,
                modifier = Modifier.padding(horizontal = 18.dp, vertical = 10.dp),
            )
        }
    }
}

/** Where `image` is drawn fitted in the area, before the editor says where (`photoRect`). */
private fun fit(image: ImageBitmap, size: IntSize, margin: Float): Rect {
    val (w, h) = size.width - 2 * margin to size.height - 2 * margin
    val f = minOf(w / image.width, h / image.height)
    val (iw, ih) = image.width * f to image.height * f
    return Rect(Offset(margin + (w - iw) / 2, margin + (h - ih) / 2), Size(iw, ih))
}

private fun DrawScope.draw(image: ImageBitmap, r: Rect) {
    drawImage(
        image,
        dstOffset = IntOffset(r.left.roundToInt(), r.top.roundToInt()),
        dstSize = IntSize(r.width.roundToInt(), r.height.roundToInt()),
        filterQuality = FilterQuality.Medium,
    )
}

/** Under the white lines of the crop and the masks: they are seen on any photo and any background. */
private val underLine = Color.Black.copy(alpha = 0.45f)

/** The crop: the photo outside it dimmed, its thirds, and handles a finger can find. */
private fun DrawScope.drawCrop(crop: JsonElement?, shown: Rect) {
    val r = crop["rect"]
    val box = Rect(
        Offset(shown.left + (r[0].double ?: 0.0).toFloat() * shown.width, shown.top + (r[1].double ?: 0.0).toFloat() * shown.height),
        Size((r[2].double ?: 1.0).toFloat() * shown.width, (r[3].double ?: 1.0).toFloat() * shown.height),
    )
    val dim = Path().apply {
        fillType = PathFillType.EvenOdd
        addRect(shown)
        addRect(box)
    }
    drawPath(dim, Color.Black.copy(alpha = 0.6f))
    for (t in listOf(1f / 3, 2f / 3)) {
        drawLine(Color.White.copy(alpha = 0.4f), Offset(box.left + box.width * t, box.top), Offset(box.left + box.width * t, box.bottom), 1.dp.toPx())
        drawLine(Color.White.copy(alpha = 0.4f), Offset(box.left, box.top + box.height * t), Offset(box.right, box.top + box.height * t), 1.dp.toPx())
    }
    drawRect(underLine, box.topLeft, box.size, style = Stroke(3.5.dp.toPx()))
    drawRect(Color.White, box.topLeft, box.size, style = Stroke(1.5.dp.toPx()))
    // L-shaped corners, as the camera apps draw them.
    val l = 18.dp.toPx()
    val w = 4.dp.toPx()
    val corners = Path()
    for ((x, y) in listOf(box.left to box.top, box.right to box.top, box.left to box.bottom, box.right to box.bottom)) {
        val sx = if (x == box.left) 1 else -1
        val sy = if (y == box.top) 1 else -1
        corners.apply { moveTo(x + sx * l, y); lineTo(x, y); lineTo(x, y + sy * l) }
    }
    drawPath(corners, underLine, style = Stroke(w + 2.dp.toPx(), cap = StrokeCap.Square))
    drawPath(corners, Color.White, style = Stroke(w))
}

/** The selected mask's outline and grips, the other masks' pins, and the brush under the finger (`MaskOverlay`). */
private fun DrawScope.drawMasks(f: JsonElement?, pointer: Offset?, unit: Float, at: (JsonElement?) -> Offset) {
    val t = f["canvas"]
    if (t.isNull) return
    for (line in t["lines"].array) {
        val pts = line["points"].array.map(at)
        if (pts.size < 2) continue
        val path = Path().apply { moveTo(pts[0].x, pts[0].y); pts.drop(1).forEach { lineTo(it.x, it.y) } }
        drawPath(path, underLine, style = Stroke(3.5.dp.toPx()))
        val dash = if (line["dashed"].bool) androidx.compose.ui.graphics.PathEffect.dashPathEffect(floatArrayOf(7f, 5f)) else null
        drawPath(path, Color.White.copy(alpha = 0.95f), style = Stroke(1.5.dp.toPx(), pathEffect = dash))
    }
    for (pin in t["pins"].array) {
        drawCircle(if (pin["on"].bool) Color(0xFFD9D9D9) else Color(0xFF737373), 7.dp.toPx(), at(pin["at"]))
        drawCircle(Color.Black.copy(alpha = 0.6f), 7.dp.toPx(), at(pin["at"]), style = Stroke(1.5.dp.toPx()))
    }
    for (grip in t["grips"].array) {
        val move = grip["move"].bool
        val r = (if (move) 11 else 9).dp.toPx()
        drawCircle(if (move) Color(0xFFFFB77C) else Color.White, r, at(grip["at"]))
        drawCircle(Color.Black.copy(alpha = 0.6f), r, at(grip["at"]), style = Stroke(1.5.dp.toPx()))
    }
    val radius = t["brush"].double
    if (radius != null && pointer != null) {
        val r = radius.toFloat() * unit
        drawCircle(Color.Black.copy(alpha = 0.5f), r, pointer, style = Stroke(3.dp.toPx()))
        drawCircle(Color.White, r, pointer, style = Stroke(1.5.dp.toPx()))
    }
}

@Composable
private fun LabPreview() {
    val lab by Engine.frame("lab")
    val frame = lab
    if (Engine.s("lab").array.isNotEmpty() && frame != null) {
        androidx.compose.foundation.Image(frame, tr("Combined LUT preview"), Modifier.fillMaxSize().padding(16.dp))
    } else {
        Box(Modifier.fillMaxSize().padding(32.dp), contentAlignment = Alignment.Center) {
            Text(
                tr("Combine LUTs, grades and profile conversions: chained or mixed, each with its own intensity.\nE.g. a Fujifilm LUT for F-Log becomes a LUT for V-Log or for the Standard profile."),
                style = MaterialTheme.typography.bodyLarge,
                color = when (backdrop()) {
                    Color.Black -> Color.White
                    Color.White -> Color.Black
                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                },
                textAlign = androidx.compose.ui.text.style.TextAlign.Center,
            )
        }
    }
}
