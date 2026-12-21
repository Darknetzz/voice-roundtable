package org.roste.roundtable

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.graphics.lerp
import kotlin.math.cos
import kotlin.math.sin

// The window's own dark and light themes.
private val dark = darkColorScheme(
    primary = Color(0xFF5AAAFF),
    onPrimary = Color(0xFF0B1724),
    primaryContainer = Color(0xFF2F4B6B),
    onPrimaryContainer = Color(0xFFE6E6E6),
    secondaryContainer = Color(0xFF2F4B6B),
    onSecondaryContainer = Color(0xFFE6E6E6),
    background = Color(0xFF1B1B1B),
    onBackground = Color(0xFFE6E6E6),
    surface = Color(0xFF1B1B1B),
    onSurface = Color(0xFFE6E6E6),
    surfaceVariant = Color(0xFF303030),
    onSurfaceVariant = Color(0xFFA6A6A6),
    surfaceContainerLowest = Color(0xFF141414),
    surfaceContainerLow = Color(0xFF242424),
    surfaceContainer = Color(0xFF242424),
    surfaceContainerHigh = Color(0xFF2A2A2A),
    surfaceContainerHighest = Color(0xFF303030),
    outline = Color(0xFF6A6A6A),
    outlineVariant = Color(0xFF3A3A3A),
    error = Color(0xFFFF7B7B),
)
private val light = lightColorScheme(
    primary = Color(0xFF1F6FD1),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFCFE2FB),
    onPrimaryContainer = Color(0xFF1F1F1F),
    secondaryContainer = Color(0xFFCFE2FB),
    onSecondaryContainer = Color(0xFF1F1F1F),
    background = Color(0xFFFAFAFA),
    onBackground = Color(0xFF1F1F1F),
    surface = Color(0xFFFAFAFA),
    onSurface = Color(0xFF1F1F1F),
    surfaceVariant = Color(0xFFE9E9E9),
    onSurfaceVariant = Color(0xFF5F5F5F),
    surfaceContainerLowest = Color(0xFFF2F2F2),
    surfaceContainerLow = Color(0xFFF0F0F0),
    surfaceContainer = Color(0xFFF0F0F0),
    surfaceContainerHigh = Color(0xFFECECEC),
    surfaceContainerHighest = Color(0xFFE9E9E9),
    outline = Color(0xFF8A8A8A),
    outlineVariant = Color(0xFFD2D2D2),
    error = Color(0xFFC62828),
)

private val LocalDark = staticCompositionLocalOf { true }

@Composable
fun Look(content: @Composable () -> Unit) {
    val isDark = isSystemInDarkTheme()
    CompositionLocalProvider(LocalDark provides isDark) {
        MaterialTheme(colorScheme = if (isDark) dark else light, content = content)
    }
}

/** A tag's colour, by its name, as the window draws it: darkened on a light background. */
@Composable
fun tagColour(tag: String): Color {
    val hue = Math.toRadians(tagHue(tag).toDouble())
    val own = Color(0.72f, (0.14 * cos(hue)).toFloat(), (0.14 * sin(hue)).toFloat(), colorSpace = ColorSpaces.Oklab)
        .convert(ColorSpaces.Srgb)
    return if (LocalDark.current) own else lerp(own, Color.Black, 0.4f)
}

/** A seat's colour, darkened to be read on a light background as the window does. */
@Composable
fun seatColour(rgb: Int?): Color {
    val own = rgb?.let { Color(0xFF000000 or it.toLong()) } ?: return MaterialTheme.colorScheme.onSurfaceVariant
    return if (LocalDark.current) own else lerp(own, Color.Black, 0.4f)
}
