package com.niconex.rawvibes

import androidx.compose.runtime.Composable
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback

/** The most notches along a slider's range: near enough to feel it run, far enough apart to tell one from the next. */
private const val NOTCHES = 40

/** The steps from one notch to the next: a round number of them (1, 2 or 5, ×10ⁿ), so a notch is a round value: 5, 0.2 EV, 500 K. */
private fun Param.notch(): Long {
    val least = (steps(max) - steps(min) + NOTCHES - 1) / NOTCHES
    var ten = 1L
    while (true) {
        for (n in longArrayOf(1, 2, 5)) if (n * ten >= least) return n * ten
        ten *= 10
    }
}

/**
 * What a slider moved from `was` to `v` feels like: a firm stop at either end, a clear tick on reaching (or jumping over)
 * its resting value, so it is found again without looking, and a faint one for each notch reached. Counted in whole steps:
 * tenths and hundredths are not exact.
 */
fun Param.feel(was: Double, v: Double): HapticFeedbackType? {
    val (a, b, rest) = listOf(steps(was), steps(v), steps(rest()))
    // The last notch at or behind the value, on the way it is going: reached, not left.
    fun passed(x: Long) = if (b > a) Math.floorDiv(x, notch()) else Math.floorDiv(-x, notch())
    return when {
        a == b -> null
        b == steps(min) || b == steps(max) -> HapticFeedbackType.GestureThresholdActivate
        a != rest && (a < rest) != (b < rest) || b == rest -> HapticFeedbackType.SegmentTick
        passed(a) != passed(b) -> HapticFeedbackType.SegmentFrequentTick
        else -> null
    }
}

fun HapticFeedback.slide(param: Param, was: Double, v: Double) {
    param.feel(was, v)?.let(::performHapticFeedback)
}

/** `run` for a button, felt as `type`: a click, `Confirm` for what is done, `Reject` for what is taken away or put back. */
@Composable
fun felt(type: HapticFeedbackType = HapticFeedbackType.ContextClick, run: () -> Unit): () -> Unit {
    val haptics = LocalHapticFeedback.current
    return {
        haptics.performHapticFeedback(type)
        run()
    }
}

/** `set` for a switch, felt on and off. */
@Composable
fun feltSwitch(set: (Boolean) -> Unit): (Boolean) -> Unit {
    val haptics = LocalHapticFeedback.current
    return {
        haptics.performHapticFeedback(if (it) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
        set(it)
    }
}
