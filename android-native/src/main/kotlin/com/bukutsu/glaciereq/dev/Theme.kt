package com.bukutsu.glaciereq.dev

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext

internal data class ThemeOption(val id: String, val label: String, val description: String)

internal val themeOptions = listOf(
    ThemeOption("system", "System (Material You)", "Colors from your wallpaper and system theme"),
    ThemeOption("auto", "Auto (system theme)", "Glacier colors that follow light or dark mode"),
    ThemeOption("tokyo-night", "Tokyo Night", "Dark blue, bright accents"),
    ThemeOption("tokyo-night-storm", "Tokyo Night Storm", "Deeper stormy night blues"),
    ThemeOption("tokyo-night-day", "Tokyo Night Day", "Light counterpart to Tokyo Night"),
    ThemeOption("nord", "Nord", "Muted arctic blues and greens"),
    ThemeOption("dracula", "Dracula", "Dark purple with pink accents"),
    ThemeOption("gruvbox-dark", "Gruvbox Dark", "Warm dark browns and oranges"),
    ThemeOption("catppuccin-mocha", "Catppuccin Mocha", "Soft dark pastels"),
    ThemeOption("catppuccin-latte", "Catppuccin Latte", "Soft light pastels"),
)

private fun palette(
    primary: Color, onPrimary: Color, surface: Color, onSurface: Color, dark: Boolean,
): ColorScheme {
    fun blend(target: Color, fraction: Float) = lerp(surface, target, fraction)
    val primaryContainer = blend(primary, 0.25f)
    val onPrimaryContainer = lerp(onSurface, primary, 0.3f)
    val secondaryContainer = blend(primary, 0.12f)
    val tertiaryContainer = blend(primary, 0.18f)
    val surfaceVariant = blend(onSurface, 0.06f)
    val onSurfaceVariant = blend(onSurface, 0.72f)
    val outline = blend(onSurface, 0.35f)
    val outlineVariant = blend(onSurface, 0.18f)
    val containerLowest = blend(onSurface, 0.02f)
    val containerLow = blend(onSurface, 0.04f)
    val container = blend(onSurface, 0.06f)
    val containerHigh = blend(onSurface, 0.09f)
    val containerHighest = blend(onSurface, 0.12f)
    return if (dark) darkColorScheme(
        primary = primary, onPrimary = onPrimary,
        primaryContainer = primaryContainer, onPrimaryContainer = onPrimaryContainer,
        secondary = blend(primary, 0.55f), onSecondary = onPrimary,
        secondaryContainer = secondaryContainer, onSecondaryContainer = onSurface,
        tertiary = blend(primary, 0.35f), onTertiary = onPrimary,
        tertiaryContainer = tertiaryContainer, onTertiaryContainer = onSurface,
        background = surface, onBackground = onSurface,
        surface = surface, onSurface = onSurface,
        surfaceVariant = surfaceVariant, onSurfaceVariant = onSurfaceVariant,
        surfaceContainerLowest = containerLowest, surfaceContainerLow = containerLow,
        surfaceContainer = container, surfaceContainerHigh = containerHigh,
        surfaceContainerHighest = containerHighest,
        outline = outline, outlineVariant = outlineVariant,
        inverseSurface = onSurface, inverseOnSurface = surface,
    ) else lightColorScheme(
        primary = primary, onPrimary = onPrimary,
        primaryContainer = primaryContainer, onPrimaryContainer = onPrimaryContainer,
        secondary = blend(primary, 0.55f), onSecondary = onPrimary,
        secondaryContainer = secondaryContainer, onSecondaryContainer = onSurface,
        tertiary = blend(primary, 0.35f), onTertiary = onPrimary,
        tertiaryContainer = tertiaryContainer, onTertiaryContainer = onSurface,
        background = surface, onBackground = onSurface,
        surface = surface, onSurface = onSurface,
        surfaceVariant = surfaceVariant, onSurfaceVariant = onSurfaceVariant,
        surfaceContainerLowest = containerLowest, surfaceContainerLow = containerLow,
        surfaceContainer = container, surfaceContainerHigh = containerHigh,
        surfaceContainerHighest = containerHighest,
        outline = outline, outlineVariant = outlineVariant,
        inverseSurface = onSurface, inverseOnSurface = surface,
    )
}

@Composable
internal fun glacierScheme(theme: String): ColorScheme {
    val systemDark = isSystemInDarkTheme()
    return when (theme) {
        "system" -> {
            val context = LocalContext.current
            if (Build.VERSION.SDK_INT >= 31) {
                if (systemDark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
            } else glacierFallback(systemDark)
        }
        "auto" -> glacierFallback(systemDark)
        "tokyo-night" -> palette(Color(0xFF7AA2F7), Color(0xFF15161E), Color(0xFF1A1B26), Color(0xFFC0CAF5), true)
        "tokyo-night-storm" -> palette(Color(0xFF7AA2F7), Color(0xFF10121C), Color(0xFF24283B), Color(0xFFC0CAF5), true)
        "tokyo-night-day" -> palette(Color(0xFF34548A), Color.White, Color(0xFFE1E2E7), Color(0xFF343B58), false)
        "nord" -> palette(Color(0xFF88C0D0), Color(0xFF2E3440), Color(0xFF2E3440), Color(0xFFECEFF4), true)
        "dracula" -> palette(Color(0xFFFF79C6), Color(0xFF282A36), Color(0xFF282A36), Color(0xFFF8F8F2), true)
        "gruvbox-dark" -> palette(Color(0xFFFABD2F), Color(0xFF282828), Color(0xFF282828), Color(0xFFEBDBB2), true)
        "catppuccin-mocha" -> palette(Color(0xFF89B4FA), Color(0xFF1E1E2E), Color(0xFF1E1E2E), Color(0xFFCDD6F4), true)
        "catppuccin-latte" -> palette(Color(0xFF1E66F5), Color.White, Color(0xFFEFF1F5), Color(0xFF4C4F69), false)
        else -> glacierFallback(systemDark)
    }
}

private fun glacierFallback(dark: Boolean): ColorScheme = if (dark) palette(
    Color(0xFF75D7E9), Color(0xFF003640), Color(0xFF0B2029), Color(0xFFE2F3F7), true,
) else palette(
    Color(0xFF00667A), Color.White, Color(0xFFF2F8FA), Color(0xFF102C36), false,
)
