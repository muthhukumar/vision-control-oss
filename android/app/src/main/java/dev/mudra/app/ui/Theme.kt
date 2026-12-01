package dev.mudra.app.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/** Same Graphite + mint "tally" palette as the desktop app. Swap here to re-theme. */
@Immutable
data class Palette(
    val bg: Color,
    val surface: Color,
    val surface2: Color,
    val line: Color,
    val fg1: Color,
    val fg2: Color,
    val fg3: Color,
    val accent: Color,
    val accentInk: Color,
    val accentSoft: Color,
    val warn: Color,
    val danger: Color,
)

val DarkPalette = Palette(
    bg = Color(0xFF0F1013), surface = Color(0xFF16171B), surface2 = Color(0xFF1F2025),
    line = Color(0x1FFFFFFF), fg1 = Color(0xFFECECF1), fg2 = Color(0xFFA9ABB5), fg3 = Color(0xFF7B7E89),
    accent = Color(0xFF7CE0C3), accentInk = Color(0xFF0D2A22), accentSoft = Color(0x247CE0C3),
    warn = Color(0xFFF2C46D), danger = Color(0xFFFF7B7B),
)

val LightPalette = Palette(
    bg = Color(0xFFEDEEF2), surface = Color(0xFFFFFFFF), surface2 = Color(0xFFF1F2F5),
    line = Color(0x1F000000), fg1 = Color(0xFF17181C), fg2 = Color(0xFF4D505A), fg3 = Color(0xFF737681),
    accent = Color(0xFF16A37F), accentInk = Color(0xFFFFFFFF), accentSoft = Color(0x1F16A37F),
    warn = Color(0xFFB07A12), danger = Color(0xFFD23F3F),
)

val LocalPalette = staticCompositionLocalOf { DarkPalette }

@Composable
fun MudraTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val p = if (dark) DarkPalette else LightPalette
    val scheme = if (dark) {
        darkColorScheme(primary = p.accent, onPrimary = p.accentInk, background = p.bg, surface = p.surface, onSurface = p.fg1, onBackground = p.fg1)
    } else {
        lightColorScheme(primary = p.accent, onPrimary = p.accentInk, background = p.bg, surface = p.surface, onSurface = p.fg1, onBackground = p.fg1)
    }
    CompositionLocalProvider(LocalPalette provides p) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}
