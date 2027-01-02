package com.niconex.rawvibes

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MonoFilterTest {
    private fun mix(vararg weights: Double) = weights.mapIndexed { i, w -> Param("$i", "$i", -200.0, 200.0, value = { w }) {} }

    @Test
    fun aFilterIsSetWhileTheSlidersHaveItsWeights() {
        val red = MonoFilter("Red", "#e5534b", listOf(100.0, 0.0, 0.0))
        // As the engine's single precision gives it back.
        assertTrue(red.isSet(mix(100.00000305, -0.0000012, 0.0000001)))
        assertFalse(red.isSet(mix(99.0, 0.0, 0.0)))
        assertFalse(red.isSet(mix(100.0, 0.0, 1.0)))
    }
}
