package org.roste.roundtable

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The same cases as the window's, in `settings.test.js`. */
class ChangelogTest {
    private val log = """
        # Changelog

        About it.

        ## [Unreleased]

        ## [0.2.0] - 2026-01-02

        ### Added

        - One [link](https://example.org)

        ## [0.1.0] - 2026-01-01

        - Two

        [Unreleased]: https://example.org/a
        [0.2.0]: https://example.org/b
    """.trimIndent()

    @Test
    fun versionsAreReadWithoutTheRest() {
        val expected = listOf(
            Version("0.2.0", "2026-01-02", "### Added\n\n- One [link](https://example.org)"),
            Version("0.1.0", "2026-01-01", "- Two"),
        )
        assertEquals(expected, versions(log))
        assertEquals(expected, versions(log.replace("\n", "\r\n")))
        val more = log.replace("## [Unreleased]\n", "## [Unreleased]\n\n- Three\n")
        assertEquals(listOf(Version("Unreleased", "", "- Three")) + expected, versions(more))
    }

    @Test
    fun everyVersionOfTheAppIsRead() {
        val own = File("../../CHANGELOG.md").readText()
        val read = versions(own).filter { it.name != "Unreleased" }
        assertEquals(Regex("(?m)^## \\[\\d").findAll(own).count(), read.size)
        for ((name, date) in read) assertTrue("$name $date", Regex("""\d+\.\d+\.\d+ \d{4}-\d\d-\d\d""").matches("$name $date"))
    }
}
