package com.bukutsu.glaciereq.dev

import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class ThemeOption(
    val id: String,
    @androidx.annotation.StringRes val labelRes: Int,
    @androidx.annotation.StringRes val descriptionRes: Int,
)

internal val themeOptions = listOf(
    ThemeOption("system", R.string.theme_system, R.string.theme_system_desc),
    ThemeOption("auto", R.string.theme_auto, R.string.theme_auto_desc),
    ThemeOption("tokyo-night", R.string.theme_tokyo_night, R.string.theme_tokyo_night_desc),
    ThemeOption("tokyo-night-storm", R.string.theme_tokyo_night_storm, R.string.theme_tokyo_night_storm_desc),
    ThemeOption("tokyo-night-day", R.string.theme_tokyo_night_day, R.string.theme_tokyo_night_day_desc),
    ThemeOption("nord", R.string.theme_nord, R.string.theme_nord_desc),
    ThemeOption("dracula", R.string.theme_dracula, R.string.theme_dracula_desc),
    ThemeOption("gruvbox-dark", R.string.theme_gruvbox_dark, R.string.theme_gruvbox_dark_desc),
    ThemeOption("catppuccin-mocha", R.string.theme_catppuccin_mocha, R.string.theme_catppuccin_mocha_desc),
    ThemeOption("catppuccin-latte", R.string.theme_catppuccin_latte, R.string.theme_catppuccin_latte_desc),
)

/**
 * Desktop design tokens (src/styles/colors.css + base.css), mapped onto
 * Material roles following the desktop's own architecture: the desktop
 * primary is a fill color, so it becomes primaryContainer; the desktop
 * ring (its emphasis/focus tone, light enough for text) becomes primary;
 * warning-foreground becomes secondary (target curves); destructive red
 * is lightened on dark themes so error text meets contrast on cards.
 * Container tones are the desktop surface ramp sorted by luminance, which
 * keeps the M3 elevation order monotonic in both light and dark themes.
 */
private data class DesktopTheme(
    val primaryFill: Color,
    val onPrimaryFill: Color,
    val background: Color,
    val foreground: Color,
    val card: Color,
    val popover: Color,
    val muted: Color,
    val border: Color,
    val accent: Color,
    val sidebar: Color,
    val errorRed: Color,
    val warning: Color,
    val tertiary: Color,
    val dark: Boolean,
)

private fun Color.contrastOn(other: Color): Float {
    val a = luminance()
    val b = other.luminance()
    return (maxOf(a, b) + 0.05f) / (minOf(a, b) + 0.05f)
}

private fun desktopPalette(t: DesktopTheme): ColorScheme {
    val ramp = listOf(t.sidebar, t.background, t.card, t.popover, t.accent)
        .sortedBy { it.luminance() }
    val errorColor = if (t.dark) lerp(t.errorRed, Color.White, 0.45f) else t.errorRed
    // M3 primary must carry text on the background: derive it from the
    // desktop fill by stepping toward white (dark) or black (light) until
    // it reaches 4.5:1, preserving the desktop hue.
    val readablePrimary = run {
        var c = t.primaryFill
        var guard = 0
        while (c.contrastOn(t.background) < 4.5f && guard++ < 24) {
            c = lerp(c, if (t.dark) Color.White else Color.Black, 0.06f)
        }
        c
    }
    fun onColor(foregroundLuminanceThreshold: Float, color: Color): Color =
        if (color.luminance() > foregroundLuminanceThreshold) t.background else Color.White
    // ColorScheme.copy() in M3 1.4 drops the inverse* roles (snackbars fell
    // back to the near-white baseline), so seed them on the builder first;
    // copy() then keeps them while overriding the remaining roles.
    val builder: ColorScheme = if (t.dark) {
        darkColorScheme(
            inverseSurface = t.popover,
            inverseOnSurface = t.foreground,
            inversePrimary = readablePrimary,
        )
    } else {
        lightColorScheme(
            inverseSurface = t.popover,
            inverseOnSurface = t.foreground,
            inversePrimary = readablePrimary,
        )
    }
    return builder.copy(
        primary = readablePrimary,
        onPrimary = if (readablePrimary.contrastOn(t.background) >= readablePrimary.contrastOn(Color.White)) t.background else Color.White,
        primaryContainer = t.primaryFill,
        onPrimaryContainer = t.onPrimaryFill,
        secondary = t.warning,
        onSecondary = onColor(0.3f, t.warning),
        secondaryContainer = t.accent,
        onSecondaryContainer = t.foreground,
        tertiary = t.tertiary,
        onTertiary = onColor(0.4f, t.tertiary),
        tertiaryContainer = lerp(t.tertiary, t.card, 0.72f),
        onTertiaryContainer = t.foreground,
        error = errorColor,
        onError = if (t.dark) t.background else Color.White,
        errorContainer = lerp(errorColor, t.card, 0.75f),
        onErrorContainer = t.foreground,
        background = t.background,
        onBackground = t.foreground,
        surface = t.background,
        onSurface = t.foreground,
        surfaceVariant = t.card,
        onSurfaceVariant = t.muted,
        surfaceContainerLowest = ramp[0],
        surfaceContainerLow = ramp[1],
        surfaceContainer = ramp[2],
        surfaceContainerHigh = ramp[3],
        surfaceContainerHighest = ramp[4],
        outline = t.border,
        outlineVariant = lerp(t.border, t.background, 0.35f),
        inverseSurface = t.popover,
        inverseOnSurface = t.foreground,
        inversePrimary = readablePrimary,
    )
}

private val tokyoNight = DesktopTheme(
    primaryFill = Color(0xFF5370B5), onPrimaryFill = Color.White,
    background = Color(0xFF20212B), foreground = Color(0xFFC4C8DA),
    card = Color(0xFF1E1F27), popover = Color(0xFF262832), muted = Color(0xFF989CAD),
    border = Color(0xFF30323D), accent = Color(0xFF2C2E3B), sidebar = Color(0xFF1D1E26),
    errorRed = Color(0xFFFF6467), warning = Color(0xFFFFB900), tertiary = Color(0xFFA6BDCF),
    dark = true,
)

private val tokyoNightStorm = DesktopTheme(
    primaryFill = Color(0xFF5370B5), onPrimaryFill = Color.White,
    background = Color(0xFF282B35), foreground = Color(0xFFCCD0E0),
    card = Color(0xFF252832), popover = Color(0xFF2E323E), muted = Color(0xFFA7ACBE),
    border = Color(0xFF393E4C), accent = Color(0xFF353A48), sidebar = Color(0xFF23262F),
    errorRed = Color(0xFFFF7070), warning = Color(0xFFFFB900), tertiary = Color(0xFFA6BDCF),
    dark = true,
)

private val tokyoNightDay = DesktopTheme(
    primaryFill = Color(0xFF426CB3), onPrimaryFill = Color.White,
    background = Color(0xFFDFE1E9), foreground = Color(0xFF343B59),
    card = Color(0xFFF8F9FB), popover = Color(0xFFF7F8FA), muted = Color(0xFF565F89),
    border = Color(0xFFD6D7E0), accent = Color(0xFFCCD1E1), sidebar = Color(0xFFD0D4E0),
    errorRed = Color(0xFFC10007), warning = Color(0xFF993E00), tertiary = Color(0xFF087E9C),
    dark = false,
)

private val nord = DesktopTheme(
    primaryFill = Color(0xFF42576B), onPrimaryFill = Color(0xFFECEFF4),
    background = Color(0xFF2E3440), foreground = Color(0xFFECEFF4),
    card = Color(0xFF3B4252), popover = Color(0xFF434C5E), muted = Color(0xFFAEB9D0),
    border = Color(0xFF4C566A), accent = Color(0xFF434C5E), sidebar = Color(0xFF242933),
    errorRed = Color(0xFFBF616A), warning = Color(0xFFEBCB8B), tertiary = Color(0xFF88C0D0),
    dark = true,
)

private val dracula = DesktopTheme(
    primaryFill = Color(0xFF574E70), onPrimaryFill = Color(0xFFF8F8F2),
    background = Color(0xFF191A21), foreground = Color(0xFFF8F8F2),
    card = Color(0xFF282A36), popover = Color(0xFF343746), muted = Color(0xFF9AA7C8),
    border = Color(0xFF44475A), accent = Color(0xFF343746), sidebar = Color(0xFF21222C),
    errorRed = Color(0xFFFF5555), warning = Color(0xFFF1FA8C), tertiary = Color(0xFF8BE9FD),
    dark = true,
)

private val gruvboxDark = DesktopTheme(
    primaryFill = Color(0xFF4D5844), onPrimaryFill = Color(0xFFFBF1C7),
    background = Color(0xFF282828), foreground = Color(0xFFEBDBB2),
    card = Color(0xFF3C3836), popover = Color(0xFF32302F), muted = Color(0xFFB8AD96),
    border = Color(0xFF504945), accent = Color(0xFF32302F), sidebar = Color(0xFF1D2021),
    errorRed = Color(0xFFFB4934), warning = Color(0xFFFABD2F), tertiary = Color(0xFF8EC07C),
    dark = true,
)

private val catppuccinMocha = DesktopTheme(
    primaryFill = Color(0xFF5E526F), onPrimaryFill = Color(0xFFEAE5F2),
    background = Color(0xFF1E1E2E), foreground = Color(0xFFCDD6F4),
    card = Color(0xFF313244), popover = Color(0xFF45475A), muted = Color(0xFFA0A8C0),
    border = Color(0xFF585B70), accent = Color(0xFF45475A), sidebar = Color(0xFF181825),
    errorRed = Color(0xFFF38BA8), warning = Color(0xFFF9E2AF), tertiary = Color(0xFF89DCEB),
    dark = true,
)

private val catppuccinLatte = DesktopTheme(
    primaryFill = Color(0xFF665A7A), onPrimaryFill = Color.White,
    background = Color(0xFFE6E9EF), foreground = Color(0xFF4C4F69),
    card = Color(0xFFEFF1F5), popover = Color(0xFFEFF1F5), muted = Color(0xFF4E516B),
    border = Color(0xFFCCD0DA), accent = Color(0xFFC2C6D0), sidebar = Color(0xFFDCE0E8),
    errorRed = Color(0xFFB91C1C), warning = Color(0xFF854D0E), tertiary = Color(0xFF01567A),
    dark = false,
)

/**
 * Curve colors for the response graph. Desktop themes keep the design
 * palette; the System (Material You) theme derives its hues from the device
 * palette so overlays follow the wallpaper like everything else.
 */
internal val LocalCurvePalette = staticCompositionLocalOf<List<Color>> { emptyList() }

internal fun curvePalette(theme: String, scheme: ColorScheme): List<Color> {
    val dark = scheme.background.luminance() < 0.5f
    val desktop = if (dark) listOf(
        Color(0xFFEE8794), Color(0xFFEAB065), Color(0xFFD9D66F), Color(0xFF82C58C),
        Color(0xFF4CB1AA), Color(0xFF77D4EF), Color(0xFF8498ED), Color(0xFFBB8CDE),
    ) else listOf(
        Color(0xFFB52E4A), Color(0xFFA85817), Color(0xFF84700C), Color(0xFF347C3D),
        Color(0xFF16736E), Color(0xFF087E9C), Color(0xFF405CC4), Color(0xFF8543AF),
    )
    if (theme != "system") return desktop
    val hsv = FloatArray(3)
    android.graphics.Color.colorToHSV(scheme.primary.toArgb(), hsv)
    val saturation = if (dark) hsv[1].coerceIn(0.35f, 0.62f) else hsv[1].coerceIn(0.45f, 0.72f)
    val value = if (dark) 0.92f else 0.55f
    return List(8) { index ->
        val hue = (hsv[0] + index * 45f) % 360f
        Color(android.graphics.Color.HSVToColor(floatArrayOf(hue, saturation, value)))
    }
}

/**
 * Android publishes the wallpaper palette as fixed tone steps per color
 * family. Mapping those tones onto M3 roles ourselves keeps the app on
 * exactly the palette the device shows: dynamicDarkColorScheme has been
 * observed returning a different scheme (blue) than the accent resources
 * it reads (green) on One UI, and this way what we log is what we draw.
 */
private val toneSteps = intArrayOf(100, 99, 95, 90, 80, 70, 60, 50, 40, 30, 20, 10, 0)

@RequiresApi(31)
private val accent1 = intArrayOf(
    android.R.color.system_accent1_0, android.R.color.system_accent1_10, android.R.color.system_accent1_50,
    android.R.color.system_accent1_100, android.R.color.system_accent1_200, android.R.color.system_accent1_300,
    android.R.color.system_accent1_400, android.R.color.system_accent1_500, android.R.color.system_accent1_600,
    android.R.color.system_accent1_700, android.R.color.system_accent1_800, android.R.color.system_accent1_900,
    android.R.color.system_accent1_1000,
)

@RequiresApi(31)
private val accent2 = intArrayOf(
    android.R.color.system_accent2_0, android.R.color.system_accent2_10, android.R.color.system_accent2_50,
    android.R.color.system_accent2_100, android.R.color.system_accent2_200, android.R.color.system_accent2_300,
    android.R.color.system_accent2_400, android.R.color.system_accent2_500, android.R.color.system_accent2_600,
    android.R.color.system_accent2_700, android.R.color.system_accent2_800, android.R.color.system_accent2_900,
    android.R.color.system_accent2_1000,
)

@RequiresApi(31)
private val accent3 = intArrayOf(
    android.R.color.system_accent3_0, android.R.color.system_accent3_10, android.R.color.system_accent3_50,
    android.R.color.system_accent3_100, android.R.color.system_accent3_200, android.R.color.system_accent3_300,
    android.R.color.system_accent3_400, android.R.color.system_accent3_500, android.R.color.system_accent3_600,
    android.R.color.system_accent3_700, android.R.color.system_accent3_800, android.R.color.system_accent3_900,
    android.R.color.system_accent3_1000,
)

@RequiresApi(31)
private val neutral1 = intArrayOf(
    android.R.color.system_neutral1_0, android.R.color.system_neutral1_10, android.R.color.system_neutral1_50,
    android.R.color.system_neutral1_100, android.R.color.system_neutral1_200, android.R.color.system_neutral1_300,
    android.R.color.system_neutral1_400, android.R.color.system_neutral1_500, android.R.color.system_neutral1_600,
    android.R.color.system_neutral1_700, android.R.color.system_neutral1_800, android.R.color.system_neutral1_900,
    android.R.color.system_neutral1_1000,
)

@RequiresApi(31)
private val neutral2 = intArrayOf(
    android.R.color.system_neutral2_0, android.R.color.system_neutral2_10, android.R.color.system_neutral2_50,
    android.R.color.system_neutral2_100, android.R.color.system_neutral2_200, android.R.color.system_neutral2_300,
    android.R.color.system_neutral2_400, android.R.color.system_neutral2_500, android.R.color.system_neutral2_600,
    android.R.color.system_neutral2_700, android.R.color.system_neutral2_800, android.R.color.system_neutral2_900,
    android.R.color.system_neutral2_1000,
)

/** One tone of a family; steps between published tones are interpolated. */
private fun tone(context: android.content.Context, family: IntArray, tone: Int): Color {
    for (index in 1 until family.size) {
        val high = toneSteps[index - 1]
        val low = toneSteps[index]
        if (tone <= high && tone >= low) {
            val upper = Color(context.getColor(family[index - 1]))
            val lower = Color(context.getColor(family[index]))
            val fraction = if (high == low) 0f else (high - tone).toFloat() / (high - low)
            return lerp(upper, lower, fraction)
        }
    }
    return Color(context.getColor(family.last()))
}

/** M3 scheme built from the device's published wallpaper palette. */
@RequiresApi(31)
internal fun systemScheme(context: android.content.Context, dark: Boolean): ColorScheme {
    fun a1(tone: Int) = tone(context, accent1, tone)
    fun a2(tone: Int) = tone(context, accent2, tone)
    fun a3(tone: Int) = tone(context, accent3, tone)
    fun n1(tone: Int) = tone(context, neutral1, tone)
    fun n2(tone: Int) = tone(context, neutral2, tone)
    val surfaceTint = if (dark) a1(80) else a1(40)
    return if (dark) darkColorScheme(
        primary = a1(80), onPrimary = a1(20), primaryContainer = a1(30),
        onPrimaryContainer = a1(90), inversePrimary = a1(40),
        secondary = a2(80), onSecondary = a2(20), secondaryContainer = a2(30), onSecondaryContainer = a2(90),
        tertiary = a3(80), onTertiary = a3(20), tertiaryContainer = a3(30), onTertiaryContainer = a3(90),
        background = n1(6), onBackground = n1(90), surface = n1(6), onSurface = n1(90),
        surfaceVariant = n2(30), onSurfaceVariant = n2(80), surfaceTint = surfaceTint,
        inverseSurface = n1(90), inverseOnSurface = n1(20),
        outline = n2(60), outlineVariant = n2(30),
        surfaceBright = n1(24), surfaceDim = n1(6),
        surfaceContainerLowest = n1(4), surfaceContainerLow = n1(10), surfaceContainer = n1(12),
        surfaceContainerHigh = n1(17), surfaceContainerHighest = n1(22),
        error = Color(0xFFFFB4AB), onError = Color(0xFF690005),
        errorContainer = Color(0xFF93000A), onErrorContainer = Color(0xFFFFDAD6),
    ) else lightColorScheme(
        primary = a1(40), onPrimary = a1(100), primaryContainer = a1(90),
        onPrimaryContainer = a1(10), inversePrimary = a1(80),
        secondary = a2(40), onSecondary = a2(100), secondaryContainer = a2(90), onSecondaryContainer = a2(10),
        tertiary = a3(40), onTertiary = a3(100), tertiaryContainer = a3(90), onTertiaryContainer = a3(10),
        background = n1(98), onBackground = n1(10), surface = n1(98), onSurface = n1(10),
        surfaceVariant = n2(90), onSurfaceVariant = n2(30), surfaceTint = surfaceTint,
        inverseSurface = n1(20), inverseOnSurface = n1(95),
        outline = n2(50), outlineVariant = n2(80),
        surfaceBright = n1(98), surfaceDim = n1(87),
        surfaceContainerLowest = n1(100), surfaceContainerLow = n1(96), surfaceContainer = n1(94),
        surfaceContainerHigh = n1(92), surfaceContainerHighest = n1(90),
        error = Color(0xFFB3261E), onError = Color(0xFFFFFFFF),
        errorContainer = Color(0xFFF9DEDC), onErrorContainer = Color(0xFF410E0B),
    )
}

@Composable
internal fun glacierScheme(theme: String): ColorScheme {
    val systemDark = isSystemInDarkTheme()
    return when (theme) {
        "system" -> {
            val context = LocalContext.current
            if (Build.VERSION.SDK_INT >= 31) {
                systemScheme(context, systemDark)
            } else desktopPalette(if (systemDark) tokyoNight else tokyoNightDay)
        }
        "auto" -> desktopPalette(if (systemDark) tokyoNight else tokyoNightDay)
        "tokyo-night" -> desktopPalette(tokyoNight)
        "tokyo-night-storm" -> desktopPalette(tokyoNightStorm)
        "tokyo-night-day" -> desktopPalette(tokyoNightDay)
        "nord" -> desktopPalette(nord)
        "dracula" -> desktopPalette(dracula)
        "gruvbox-dark" -> desktopPalette(gruvboxDark)
        "catppuccin-mocha" -> desktopPalette(catppuccinMocha)
        "catppuccin-latte" -> desktopPalette(catppuccinLatte)
        else -> desktopPalette(if (systemDark) tokyoNight else tokyoNightDay)
    }
}

/**
 * Desktop type scale (base.css): title 22, subtitle 18, body 16, label 13,
 * small 12, caption 11. Sans is the platform UI font on both (Roboto on
 * Android, system sans on desktop); numeric/mono surfaces use Monospace.
 */
internal val glacierTypography = Typography(
    headlineLarge = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 22.sp, lineHeight = 28.sp),
    headlineMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 22.sp, lineHeight = 28.sp),
    headlineSmall = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 22.sp, lineHeight = 28.sp),
    titleLarge = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 22.sp, lineHeight = 28.sp),
    titleMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 18.sp, lineHeight = 24.sp),
    labelLarge = TextStyle(
        fontFamily = FontFamily.SansSerif, fontSize = 13.sp, lineHeight = 16.sp,
        fontWeight = FontWeight.Medium,
    ),
    labelMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 12.sp, lineHeight = 16.sp),
    labelSmall = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 11.sp, lineHeight = 16.sp),
)

/** Desktop radii: controls 6dp, cards 10dp (tokens.css). */
internal val glacierShapes = Shapes(
    extraSmall = androidx.compose.foundation.shape.RoundedCornerShape(4.dp),
    small = androidx.compose.foundation.shape.RoundedCornerShape(6.dp),
    medium = androidx.compose.foundation.shape.RoundedCornerShape(10.dp),
    large = androidx.compose.foundation.shape.RoundedCornerShape(12.dp),
    extraLarge = androidx.compose.foundation.shape.RoundedCornerShape(16.dp),
)
