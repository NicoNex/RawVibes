package com.niconex.rawvibes

import org.junit.Assert.assertEquals
import org.junit.Test

class MonoFilterTest {
    private val luma = listOf(21.3, 71.5, 7.2)

    private fun mix(vararg weights: Double) =
        weights.mapIndexed { i, w -> Param("$i", "$i", -200.0, 200.0, neutral = { luma[i] }, value = { w }) {} }

    private fun set(vararg weights: Double) = monoFilters.filter { it.isSet(mix(*weights)) }.map { it.name }

    @Test
    fun theFilterWithTheseWeightsIsSetAndNoOther() {
        assertEquals(listOf("No filter"), set(21.3, 71.5, 7.2))
        assertEquals(listOf("Yellow"), set(34.0, 66.0, 0.0))
        // As the engine's single precision gives it back.
        assertEquals(listOf("Red"), set(100.00000305, -0.0000012, 0.0000001))
        assertEquals(emptyList<String>(), set(99.0, 0.0, 0.0))
    }

    @Test
    fun eachKeepsAGreyAsBright() {
        val mix = mix(0.0, 0.0, 0.0)
        for (f in monoFilters) assertEquals(f.name, 100.0, mix.withIndex().sumOf { (i, p) -> f.weight(i, p) }, 1e-9)
    }
}
