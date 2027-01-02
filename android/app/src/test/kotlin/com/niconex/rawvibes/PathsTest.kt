package com.niconex.rawvibes

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class PathsTest {
    @get:Rule
    val dir = TemporaryFolder()

    @Test
    fun aProposedNameIsNeverTaken() {
        assertEquals("P1057", Paths.free(dir.root, "P1057", ".cube"))
        dir.newFile("P1057.cube")
        dir.newFile("P1057-1.cube")
        assertEquals("P1057-2", Paths.free(dir.root, "P1057", ".cube"))
        assertEquals("P1057", Paths.free(dir.root, "P1057", ".vlt"))
    }

    @Test
    fun aHaldKeepsWhatSaysItIsALut() {
        assertEquals("_hald.png", Paths.ending("P1057_709_64_hald.png"))
        assertEquals(".png", Paths.ending("P1057_edit.png"))
        assertEquals(".cube", Paths.ending("v1.2_33.cube"))
    }

    @Test
    fun aTypedNameStaysInItsFolder() {
        assertEquals("etcpasswd", Paths.clean("../../etc/passwd"))
        assertEquals("Tramonto caldo v1.2", Paths.clean("Tramonto caldo v1.2"))
        assertEquals("ab", Paths.clean(" .a:\n\\b?"))
    }
}
