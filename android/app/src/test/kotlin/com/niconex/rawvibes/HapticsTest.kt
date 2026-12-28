package com.niconex.rawvibes

import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.hapticfeedback.HapticFeedbackType.Companion.GestureThresholdActivate
import androidx.compose.ui.hapticfeedback.HapticFeedbackType.Companion.SegmentFrequentTick
import androidx.compose.ui.hapticfeedback.HapticFeedbackType.Companion.SegmentTick
import org.junit.Assert.assertEquals
import org.junit.Test

class HapticsTest {
    private fun param(min: Double, max: Double, decimals: Int, rest: Double) =
        Param("t", "t", min, max, decimals, neutral = { rest }, value = { null }) {}

    /** The values felt as `type` on the way from `from` to `to`, one step at a time. */
    private fun Param.felt(type: HapticFeedbackType, from: Double, to: Double): List<Double> {
        val way = if (steps(to) > steps(from)) 1 else -1
        val step = snap(min + Math.pow(10.0, -decimals.toDouble())) - min
        return generateSequence(steps(from)) { it + way }.takeWhile { it != steps(to) + way }
            .map { snap(it * step) }.zipWithNext().filter { (a, b) -> feel(a, b) == type }.map { it.second }.toList()
    }

    private fun assertValues(want: List<Double>, got: List<Double>) = assertEquals(want.map { "%.2f".format(it) }, got.map { "%.2f".format(it) })

    @Test
    fun notchesAreRoundValuesReachedFromEitherSide() {
        val contrast = param(-100.0, 100.0, 0, 0.0)
        assertValues(listOf(5.0, 10.0, 15.0), contrast.felt(SegmentFrequentTick, 0.0, 17.0))
        assertValues(listOf(15.0, 10.0, 5.0), contrast.felt(SegmentFrequentTick, 17.0, 0.0))
        assertValues(listOf(0.2, 0.4), param(-3.0, 3.0, 2, 0.0).felt(SegmentFrequentTick, 0.0, 0.5))
        // From the round values, not from the camera's white balance.
        assertValues(listOf(5500.0, 6000.0), param(2000.0, 12000.0, 0, 5234.6).felt(SegmentFrequentTick, 5240.0, 6100.0))
    }

    @Test
    fun aCoarseSliderIsFeltAtEveryStep() {
        val headroom = param(1.0, 3.0, 1, 2.0)
        assertValues((11..19).map { it / 10.0 }, headroom.felt(SegmentFrequentTick, 1.0, 1.9))
        assertValues((21..29).map { it / 10.0 }, headroom.felt(SegmentFrequentTick, 2.0, 2.9))
    }

    @Test
    fun theRestingValueIsFeltOnceAndNotOnLeaving() {
        val p = param(-100.0, 100.0, 0, 0.0)
        assertValues(listOf(0.0), p.felt(SegmentTick, -4.0, 4.0))
        assertEquals(SegmentTick, p.feel(-7.0, 9.0))
        assertEquals(null, p.feel(0.0, 1.0))
    }

    @Test
    fun theEndsAreFirm() {
        val p = param(0.5, 2.0, 1, 0.5)
        assertEquals(GestureThresholdActivate, p.feel(1.9, 2.0))
        assertEquals(GestureThresholdActivate, p.feel(0.7, 0.5))
        assertEquals(null, p.feel(2.0, 2.0))
    }
}
