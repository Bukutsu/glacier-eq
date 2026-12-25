package com.bukutsu.glaciereq.dev

import android.content.res.AssetManager
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.lerp
import org.json.JSONArray
import org.json.JSONObject
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class ThemeOption(
    val id: String,
    @androidx.annotation.StringRes val labelRes: Int,
)

internal val themeOptions = listOf(
    ThemeOption("auto", R.string.theme_auto),
    ThemeOption("system", R.string.theme_system),
    ThemeOption("glacier", R.string.theme_glacier),
    ThemeOption("glacier-light", R.string.theme_glacier_light),
    ThemeOption("tokyo-night", R.string.theme_tokyo_night),
    ThemeOption("tokyo-night-storm", R.string.theme_tokyo_night_storm),
    ThemeOption("tokyo-night-day", R.string.theme_tokyo_night_day),
    ThemeOption("nord", R.string.theme_nord),
    ThemeOption("dracula", R.string.theme_dracula),
    ThemeOption("gruvbox-dark", R.string.theme_gruvbox_dark),
    ThemeOption("catppuccin-mocha", R.string.theme_catppuccin_mocha),
    ThemeOption("catppuccin-latte", R.string.theme_catppuccin_latte),
    ThemeOption("custom", R.string.theme_custom),
)

/** What new installs use: Glacier, following the system's light or dark mode. */
internal const val DEFAULT_THEME = "auto"

/**
 * Desktop design tokens (data/glacier-themes.json), mapped onto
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
    val curve: Color,
    val grid: Color,
    val gridStrong: Color,
    val onPlot: Color,
    val plotColors: List<Color>,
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

/**
 * Desktop themes from the shared glacier-themes.json (repo-root data/,
 * parsed by glacier-app through the bridge). The asset ships with the
 * shared data directory; token values are never duplicated in Kotlin.
 */
private fun loadDesktopThemes(context: android.content.Context): Map<String, DesktopTheme> {
    val json = context.assets.open("glacier-themes.json").bufferedReader().use { it.readText() }
    val array = JSONArray(AppStores.core.themeTokens(json))
    fun color(entry: JSONObject, key: String) =
        Color(android.graphics.Color.parseColor(entry.getString(key)))
    return List(array.length()) { array.getJSONObject(it) }.associate { entry ->
        entry.getString("id") to DesktopTheme(
            primaryFill = color(entry, "primaryFill"),
            onPrimaryFill = color(entry, "onPrimaryFill"),
            background = color(entry, "background"),
            foreground = color(entry, "foreground"),
            card = color(entry, "card"),
            popover = color(entry, "popover"),
            muted = color(entry, "muted"),
            border = color(entry, "border"),
            accent = color(entry, "accent"),
            sidebar = color(entry, "sidebar"),
            errorRed = color(entry, "errorRed"),
            warning = color(entry, "warning"),
            tertiary = color(entry, "tertiary"),
            curve = color(entry, "curve"),
            grid = color(entry, "grid"),
            gridStrong = color(entry, "gridStrong"),
            onPlot = color(entry, "onPlot"),
            plotColors = entry.getJSONArray("plotColors").let { array ->
                List(array.length()) { Color(android.graphics.Color.parseColor(array.getString(it))) }
            },
            dark = entry.getBoolean("dark"),
        )
    }
}

/**
 * What Material's color roles cannot say, named as in the desktop's design.rs.
 * Fields are translucent, so they suit any surface.
 */
internal class GlacierColors(
    val card: Color,
    val field: Color,
    val chosenSegment: Color,
    val sidebar: Color,
    val popover: Color,
    val selected: Color,
    val curve: Color,
    val grid: Color,
    val gridStrong: Color,
    val onPlot: Color,
    val plotColors: List<Color>,
) {
    fun band(index: Int): Color = plotColors[index % plotColors.size]
}

internal val LocalGlacierColors = staticCompositionLocalOf<GlacierColors> { error("No Glacier theme") }

internal class GlacierTheme(val scheme: ColorScheme, val colors: GlacierColors)

private fun themeOf(t: DesktopTheme): GlacierTheme {
    val scheme = desktopPalette(t)
    return GlacierTheme(scheme, glacierColors(scheme, t.sidebar, t.popover, t.curve, t.grid, t.gridStrong, t.onPlot, t.plotColors))
}

private fun glacierColors(
    scheme: ColorScheme, sidebar: Color, popover: Color, curve: Color, grid: Color, gridStrong: Color,
    onPlot: Color, plotColors: List<Color>,
): GlacierColors {
    val foreground = scheme.onBackground
    val light = scheme.background.luminance() > 0.5f
    return GlacierColors(
        card = foreground.copy(alpha = 0.04f).compositeOver(scheme.background),
        field = foreground.copy(alpha = 0.07f),
        chosenSegment = if (light) scheme.background else foreground.copy(alpha = 0.14f),
        sidebar = sidebar,
        popover = popover,
        selected = scheme.secondaryContainer,
        curve = curve,
        grid = grid,
        gridStrong = gridStrong,
        onPlot = onPlot,
        plotColors = plotColors,
    )
}

/** Themes without tokens of their own: a custom one and the wallpaper's. */
private fun derivedTheme(scheme: ColorScheme, base: DesktopTheme, plotColors: List<Color>) = GlacierTheme(
    scheme,
    glacierColors(
        scheme,
        sidebar = if (base.dark) scheme.surfaceContainerLowest else scheme.surfaceContainer,
        popover = scheme.surfaceContainerHigh,
        curve = scheme.primary,
        grid = scheme.onBackground.copy(alpha = 0.06f),
        gridStrong = scheme.onBackground.copy(alpha = 0.16f),
        onPlot = base.onPlot,
        plotColors = plotColors,
    ),
)

/** Band hues spread out from the wallpaper's own accent. */
private fun wallpaperPlotColors(scheme: ColorScheme, dark: Boolean): List<Color> {
    val hsv = FloatArray(3)
    android.graphics.Color.colorToHSV(scheme.primary.toArgb(), hsv)
    val saturation = if (dark) hsv[1].coerceIn(0.35f, 0.62f) else hsv[1].coerceIn(0.45f, 0.72f)
    val value = if (dark) 0.92f else 0.55f
    return List(10) { index ->
        Color(android.graphics.Color.HSVToColor(floatArrayOf((hsv[0] + index * 36f) % 360f, saturation, value)))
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
internal fun glacierTheme(theme: String, customTheme: CustomThemeData? = null): GlacierTheme {
    val systemDark = isSystemInDarkTheme()
    val context = LocalContext.current
    val themes = remember(context) { loadDesktopThemes(context) }
    fun glacier(dark: Boolean) = themes.getValue(if (dark) "glacier" else "glacier-light")
    return remember(theme, customTheme, systemDark, themes) {
        when {
            theme == "system" && Build.VERSION.SDK_INT >= 31 -> {
                val scheme = systemScheme(context, systemDark)
                derivedTheme(scheme, glacier(systemDark), wallpaperPlotColors(scheme, systemDark))
            }
            theme == "custom" -> {
                val custom = resolveCustomColorScheme(customTheme)
                val base = glacier(custom.isDark)
                derivedTheme(custom.scheme, base, base.plotColors)
            }
            theme == "gruvbox-dark" -> themeOf(themes.getValue("gruvbox"))
            else -> themeOf(themes[theme] ?: glacier(systemDark))
        }
    }
}

/** Inter, the desktop's font, from the same file. */
@OptIn(ExperimentalTextApi::class)
private fun interFamily(assets: AssetManager) = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold).map { weight ->
        Font("fonts/InterVariable.ttf", assets, weight, variationSettings = FontVariation.Settings(weight, FontStyle.Normal))
    },
)

/** The desktop's type scale, one step larger where a phone is read from further away. */
internal fun glacierTypography(assets: AssetManager): Typography {
    val inter = interFamily(assets)
    fun style(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) =
        TextStyle(fontFamily = inter, fontSize = size.sp, lineHeight = line.sp, fontWeight = weight, letterSpacing = 0.sp)
    val title = style(17, 24, FontWeight.Medium)
    return Typography(
        displayLarge = title, displayMedium = title, displaySmall = title,
        headlineLarge = style(20, 28, FontWeight.SemiBold), headlineMedium = title, headlineSmall = title,
        titleLarge = title,
        titleMedium = style(16, 22, FontWeight.Medium),
        titleSmall = style(14, 20, FontWeight.Medium),
        bodyLarge = style(14, 20), bodyMedium = style(14, 20), bodySmall = style(13, 19),
        labelLarge = style(14, 20, FontWeight.Medium),
        labelMedium = style(12, 16), labelSmall = style(11, 14),
    )
}

/** Digits of equal width, so that changing numbers stay in place. */
internal val TextStyle.tabular: TextStyle get() = copy(fontFeatureSettings = "tnum")

/** Desktop radii: controls 8, cards 12. */
internal val glacierShapes = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(12.dp),
    large = RoundedCornerShape(12.dp),
    extraLarge = RoundedCornerShape(16.dp),
)
