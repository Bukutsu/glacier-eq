package com.bukutsu.glaciereq.dev

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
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
): ColorScheme = if (dark) darkColorScheme(
    primary = primary, onPrimary = onPrimary, background = surface, onBackground = onSurface,
    surface = surface, onSurface = onSurface, surfaceContainer = surface.copy(alpha = 0.92f),
    onSurfaceVariant = onSurface.copy(alpha = 0.72f), secondary = primary.copy(alpha = 0.8f),
    tertiary = primary.copy(alpha = 0.65f),
) else lightColorScheme(
    primary = primary, onPrimary = onPrimary, background = surface, onBackground = onSurface,
    surface = surface, onSurface = onSurface, surfaceContainer = surface.copy(alpha = 0.96f),
    onSurfaceVariant = onSurface.copy(alpha = 0.72f), secondary = primary.copy(alpha = 0.8f),
    tertiary = primary.copy(alpha = 0.65f),
)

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
