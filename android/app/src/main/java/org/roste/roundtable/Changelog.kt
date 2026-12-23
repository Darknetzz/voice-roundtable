package org.roste.roundtable

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What one version brought, in markdown. */
data class Version(val name: String, val date: String, val text: String)

private val ADDRESSES = Regex("""^\[[^\]\n]+]: .*$""", RegexOption.MULTILINE)
private val HEADING = Regex("""^## """, RegexOption.MULTILINE)
private val NAMED = Regex("""\[?([^]\n]+?)]?(?: - (.*))?""")
private val ENTRY = Regex("""^- """, RegexOption.MULTILINE)

/**
 * The versions in `CHANGELOG.md`, newest first, as `versions` in the window's `settings.js` reads them: less the
 * lines above the first one, the link addresses at the end, and a version with nothing in it yet.
 */
fun versions(changelog: String): List<Version> =
    changelog.replace("\r\n", "\n").replace(ADDRESSES, "").split(HEADING).drop(1).mapNotNull { part ->
        val (name, date) = NAMED.matchEntire(part.substringBefore('\n'))?.destructured ?: return@mapNotNull null
        Version(name, date, part.substringAfter('\n', "").trim()).takeIf { ENTRY.containsMatchIn(it.text) }
    }

/** `CHANGELOG.md` as it was when the app was built. */
@Composable
fun ChangelogPage(back: () -> Unit) {
    val assets = LocalContext.current.assets
    val all by produceState(emptyList<Version>()) {
        value = withContext(Dispatchers.IO) { versions(assets.open("CHANGELOG.md").bufferedReader().use { it.readText() }) }
    }
    Page("Changelog", back) {
        all.forEachIndexed { index, version -> key(version.name) { Brought(version, index == 0) } }
    }
}

/** A version by its name and date: a tap opens what it brought. */
@Composable
private fun Brought(version: Version, first: Boolean) {
    var open by rememberSaveable { mutableStateOf(first) }
    Row(
        Modifier.fillMaxWidth().clickable(onClickLabel = if (open) "Close" else "Open") { open = !open }
            .heightIn(min = 48.dp).padding(20.dp, 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(version.name, style = MaterialTheme.typography.titleMedium)
        Row(Modifier.weight(1f)) { Weak(version.date) }
        Icon(
            painterResource(R.drawable.ic_chevron_down),
            null,
            Modifier.rotate(if (open) 180f else 0f),
            MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (open) Prose(version.text, emptyMap(), Modifier.padding(start = 20.dp, end = 20.dp, bottom = 16.dp))
}
