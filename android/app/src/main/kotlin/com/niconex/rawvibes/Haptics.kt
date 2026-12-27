package com.niconex.rawvibes

import androidx.compose.runtime.Composable
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import kotlin.math.floor

/** A slider's notches along its range: near enough to feel it run, far enough apart to tell one from the next. */
private const val NOTCHES = 40

/**
 * A slider moved from `was` to `v`: a firm stop at either end, a clear tick at its resting value, so it is found again
 * without looking, and faint ones along the way.
 */
fun HapticFeedback.slide(param: Param, was: Double, v: Double) {
    if (v == was) return
    fun notch(x: Double) = floor((x - param.rest()) / (param.max - param.min) * NOTCHES)
    when {
        v == param.min || v == param.max -> performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
        param.crossesRest(was, v) -> performHapticFeedback(HapticFeedbackType.SegmentTick)
        notch(was) != notch(v) -> performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
    }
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
