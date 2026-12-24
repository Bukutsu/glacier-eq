package com.bukutsu.glaciereq.dev

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

internal enum class CustomColorRole(val labelRes: Int, val descRes: Int) {
    ACCENT(R.string.custom_theme_accent, R.string.custom_theme_accent_desc),
    BACKGROUND(R.string.custom_theme_background, R.string.custom_theme_background_desc),
    FOREGROUND(R.string.custom_theme_foreground, R.string.custom_theme_foreground_desc),
}

internal enum class PickerColorFormat(val label: String) {
    HEX("HEX"),
    RGB("RGB"),
    HSL("HSL"),
}

internal data class ThemeBaseColors(
    val accent: String,
    val background: String,
    val foreground: String,
    val panel: String,
    val field: String,
    val muted: String,
    val surface: String,
    val soft: String,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("accent", accent)
        .put("background", background)
        .put("foreground", foreground)
        .put("panel", panel)
        .put("field", field)
        .put("muted", muted)
        .put("surface", surface)
        .put("soft", soft)

    companion object {
        fun fromJson(obj: JSONObject): ThemeBaseColors? = runCatching {
            ThemeBaseColors(
                accent = normalizeThemeHex(obj.getString("accent")) ?: return null,
                background = normalizeThemeHex(obj.getString("background")) ?: return null,
                foreground = normalizeThemeHex(obj.getString("foreground")) ?: return null,
                panel = normalizeThemeHex(obj.getString("panel")) ?: return null,
                field = normalizeThemeHex(obj.getString("field")) ?: return null,
                muted = normalizeThemeHex(obj.getString("muted")) ?: return null,
                surface = normalizeThemeHex(obj.getString("surface")) ?: return null,
                soft = normalizeThemeHex(obj.getString("soft")) ?: return null,
            )
        }.getOrNull()
    }
}

internal data class CustomThemeData(
    val accent: String = DEFAULT_CUSTOM_ACCENT,
    val background: String = DEFAULT_CUSTOM_BACKGROUND,
    val foreground: String = DEFAULT_CUSTOM_FOREGROUND,
    val base: ThemeBaseColors? = null,
    val recent: List<String> = emptyList(),
) {
    fun colorFor(role: CustomColorRole): String = when (role) {
        CustomColorRole.ACCENT -> accent
        CustomColorRole.BACKGROUND -> background
        CustomColorRole.FOREGROUND -> foreground
    }

    fun withRole(role: CustomColorRole, rawHex: String): CustomThemeData? {
        val hex = normalizeThemeHex(rawHex) ?: return null
        val updatedRecent = recentThemeColors(listOf(hex) + recent)
        return when (role) {
            CustomColorRole.ACCENT -> copy(accent = hex, recent = updatedRecent)
            CustomColorRole.BACKGROUND -> copy(background = hex, recent = updatedRecent)
            CustomColorRole.FOREGROUND -> copy(foreground = hex, recent = updatedRecent)
        }
    }

    fun resetToBase(): CustomThemeData = when (val b = base) {
        null -> copy(
            accent = DEFAULT_CUSTOM_ACCENT,
            background = DEFAULT_CUSTOM_BACKGROUND,
            foreground = DEFAULT_CUSTOM_FOREGROUND,
        )
        else -> copy(
            accent = normalizeThemeHex(b.accent) ?: DEFAULT_CUSTOM_ACCENT,
            background = normalizeThemeHex(b.background) ?: DEFAULT_CUSTOM_BACKGROUND,
            foreground = normalizeThemeHex(b.foreground) ?: DEFAULT_CUSTOM_FOREGROUND,
        )
    }

    fun toJsonString(): String {
        val obj = JSONObject()
            .put("accent", accent)
            .put("background", background)
            .put("foreground", foreground)
        base?.let { obj.put("base", it.toJson()) }
        if (recent.isNotEmpty()) {
            val arr = JSONArray()
            recent.forEach { arr.put(it) }
            obj.put("recent", arr)
        }
        return obj.toString()
    }

    companion object {
        fun fromJsonString(raw: String?): CustomThemeData? {
            if (raw.isNullOrBlank()) return null
            return runCatching {
                val obj = JSONObject(raw)
                val accent = normalizeThemeHex(obj.optString("accent")) ?: DEFAULT_CUSTOM_ACCENT
                val background = normalizeThemeHex(obj.optString("background")) ?: DEFAULT_CUSTOM_BACKGROUND
                val foreground = normalizeThemeHex(obj.optString("foreground")) ?: DEFAULT_CUSTOM_FOREGROUND
                val base = obj.optJSONObject("base")?.let { ThemeBaseColors.fromJson(it) }
                val recentArr = obj.optJSONArray("recent")
                val recentList = buildList {
                    if (recentArr != null) {
                        for (i in 0 until recentArr.length()) {
                            recentArr.optString(i)?.let { add(it) }
                        }
                    }
                }
                CustomThemeData(accent, background, foreground, base, recentThemeColors(recentList))
            }.getOrNull()
        }
    }
}

internal data class QuickThemePalette(
    val id: String,
    val labelRes: Int,
    val background: String,
    val accent: String,
    val foreground: String,
)

internal const val DEFAULT_CUSTOM_ACCENT = "#5370b5"
internal const val DEFAULT_CUSTOM_BACKGROUND = "#20212b"
internal const val DEFAULT_CUSTOM_FOREGROUND = "#c4c8da"
private const val MAX_RECENT_COLORS = 6

internal val quickThemePalettes = listOf(
    QuickThemePalette("mauve", R.string.custom_theme_palette_mauve, "#211c26", "#b9799d", "#eee2eb"),
    QuickThemePalette("violet", R.string.custom_theme_palette_violet, "#20192d", "#a88bc9", "#eee7f6"),
    QuickThemePalette("midnight", R.string.custom_theme_palette_midnight, "#172233", "#c4a96b", "#e3eaf5"),
    QuickThemePalette("plum", R.string.custom_theme_palette_plum, "#241a29", "#c3779a", "#f0e3ee"),
)

internal fun swatchesForRole(role: CustomColorRole): List<String> = when (role) {
    CustomColorRole.ACCENT -> listOf(
        "#a8bdd4", "#9fc3c1", "#b2c2a4", "#d7c3a1", "#d6a9ba", "#c6b4d9",
        "#7797be", "#73a7a6", "#83a88e", "#c4a96b", "#c181a4", "#a88bc9",
        "#435d80", "#3e696b", "#536b50", "#866746", "#88536c", "#705884",
    )
    CustomColorRole.BACKGROUND -> listOf(
        "#e7edf5", "#e1eeee", "#e7eddf", "#f0e8d9", "#f1e4e8", "#ebe4f3",
        "#8396af", "#779c9e", "#87967d", "#ab977a", "#a88292", "#9280aa",
        "#172233", "#192a29", "#202a23", "#292523", "#241a29", "#20192d",
    )
    CustomColorRole.FOREGROUND -> listOf(
        "#e3eaf5", "#deefee", "#e6eee9", "#f0e7d8", "#eee2eb", "#eee7f6",
        "#899fbf", "#76a9a8", "#8fa581", "#b39b70", "#b58298", "#a087c0",
        "#27384f", "#23454a", "#354732", "#493a2e", "#4d3241", "#403449",
    )
}

internal fun normalizeThemeHex(value: String?): String? {
    if (value == null) return null
    val hex = value.trim().removePrefix("#").lowercase()
    return when {
        hex.length == 6 && hex.all { it in '0'..'9' || it in 'a'..'f' } -> "#$hex"
        hex.length == 3 && hex.all { it in '0'..'9' || it in 'a'..'f' } ->
            buildString(7) {
                append('#')
                hex.forEach { append(it); append(it) }
            }
        else -> null
    }
}

internal fun recentThemeColors(colors: List<String>): List<String> {
    val result = mutableListOf<String>()
    for (raw in colors) {
        val norm = normalizeThemeHex(raw) ?: continue
        if (norm !in result) {
            result += norm
            if (result.size >= MAX_RECENT_COLORS) break
        }
    }
    return result
}

private fun hexRgb(hex: String): IntArray {
    val norm = normalizeThemeHex(hex) ?: "#000000"
    return intArrayOf(
        norm.substring(1, 3).toInt(16),
        norm.substring(3, 5).toInt(16),
        norm.substring(5, 7).toInt(16),
    )
}

private fun rgbToHex(r: Int, g: Int, b: Int): String =
    "#%02x%02x%02x".format(r.coerceIn(0, 255), g.coerceIn(0, 255), b.coerceIn(0, 255))

internal fun hexToColor(hex: String): Color {
    val c = hexRgb(hex)
    return Color(c[0], c[1], c[2])
}

internal fun Color.toHexString(): String {
    val argb = toArgb()
    return rgbToHex((argb shr 16) and 0xff, (argb shr 8) and 0xff, argb and 0xff)
}

internal fun mixThemeHex(a: String, b: String, weight: Double): String {
    val ca = hexRgb(a)
    val cb = hexRgb(b)
    val t = weight.coerceIn(0.0, 1.0)
    fun mix(x: Int, y: Int) = (x * (1.0 - t) + y * t).roundToInt().coerceIn(0, 255)
    return rgbToHex(mix(ca[0], cb[0]), mix(ca[1], cb[1]), mix(ca[2], cb[2]))
}

internal fun hexLuminance(hex: String): Double {
    val c = hexRgb(hex)
    fun linear(v: Int): Double {
        val n = v / 255.0
        return if (n <= 0.04045) n / 12.92 else ((n + 0.055) / 1.055).pow(2.4)
    }
    return linear(c[0]) * 0.2126 + linear(c[1]) * 0.7152 + linear(c[2]) * 0.0722
}

private fun contrastRatio(first: Double, second: Double): Double =
    (max(first, second) + 0.05) / (min(first, second) + 0.05)

internal fun hexContrast(a: String, b: String): Double =
    contrastRatio(hexLuminance(a), hexLuminance(b))

internal fun readableHexOn(background: String): String =
    if (hexContrast(background, "#ffffff") >= hexContrast(background, "#000000")) "#ffffff" else "#000000"

internal fun isDarkThemeSwatch(hex: String): Boolean = hexLuminance(hex) < 0.08

private fun readableShade(color: String, surfaces: List<String>, ratio: Double = 4.5): String {
    val lums = surfaces.map { hexLuminance(it) }
    fun minContrast(hex: String): Double {
        val value = hexLuminance(hex)
        return lums.minOf { contrastRatio(value, it) }
    }
    if (minContrast(color) >= ratio) return color
    val white = minContrast("#ffffff")
    val black = minContrast("#000000")
    val target = if (white >= black) "#ffffff" else "#000000"
    if (max(white, black) < ratio) return target
    var low = 0.0
    var high = 1.0
    repeat(10) {
        val mid = (low + high) / 2.0
        if (minContrast(mixThemeHex(color, target, mid)) >= ratio) high = mid else low = mid
    }
    return mixThemeHex(color, target, high)
}

internal data class HsvColorData(
    val hue: Float,
    val saturation: Float,
    val brightness: Float,
)

private fun fromRgbUnit(r: Float, g: Float, b: Float, previousHue: Float): HsvColorData {
    val high = max(r, max(g, b))
    val low = min(r, min(g, b))
    val diff = high - low
    val hue = if (diff > 0f) {
        val sector = when {
            high == r -> (g - b) / diff
            high == g -> (b - r) / diff + 2f
            else -> (r - g) / diff + 4f
        }
        ((sector * 60f) + 360f) % 360f
    } else {
        ((previousHue % 360f) + 360f) % 360f
    }
    val saturation = if (high > 0f) diff / high else 0f
    return HsvColorData(hue, saturation.coerceIn(0f, 1f), high.coerceIn(0f, 1f))
}

internal fun hsvToRgbFloat(hsv: HsvColorData): FloatArray {
    val h = ((hsv.hue % 360f) + 360f) % 360f
    val s = hsv.saturation.coerceIn(0f, 1f)
    val v = hsv.brightness.coerceIn(0f, 1f)
    val chroma = v * s
    val sector = h / 60f
    val second = chroma * (1f - abs((sector % 2f) - 1f))
    val (r1, g1, b1) = when (floor(sector).toInt()) {
        0 -> Triple(chroma, second, 0f)
        1 -> Triple(second, chroma, 0f)
        2 -> Triple(0f, chroma, second)
        3 -> Triple(0f, second, chroma)
        4 -> Triple(second, 0f, chroma)
        else -> Triple(chroma, 0f, second)
    }
    val m = v - chroma
    return floatArrayOf((r1 + m).coerceIn(0f, 1f), (g1 + m).coerceIn(0f, 1f), (b1 + m).coerceIn(0f, 1f))
}

internal fun hexToHsv(hex: String, previousHue: Float = 0f): HsvColorData {
    val c = hexRgb(hex)
    return fromRgbUnit(c[0] / 255f, c[1] / 255f, c[2] / 255f, previousHue)
}

internal fun hsvToHex(hsv: HsvColorData): String {
    val rgb = hsvToRgbFloat(hsv)
    return rgbToHex((rgb[0] * 255f).roundToInt(), (rgb[1] * 255f).roundToInt(), (rgb[2] * 255f).roundToInt())
}

private fun trimDecimal(value: Float): String {
    val text = "%.2f".format(java.util.Locale.US, value)
    return text.trimEnd('0').trimEnd('.')
}

internal fun formatPickerColor(hsv: HsvColorData, format: PickerColorFormat): String = when (format) {
    PickerColorFormat.HEX -> hsvToHex(hsv).uppercase()
    PickerColorFormat.RGB -> {
        val rgb = hsvToRgbFloat(hsv)
        "${(rgb[0] * 255f).roundToInt()}, ${(rgb[1] * 255f).roundToInt()}, ${(rgb[2] * 255f).roundToInt()}"
    }
    PickerColorFormat.HSL -> {
        val v = hsv.brightness.coerceIn(0f, 1f)
        val s = hsv.saturation.coerceIn(0f, 1f)
        val l = v * (1f - s / 2f)
        val hslS = if (l == 0f || l == 1f) 0f else (v - l) / min(l, 1f - l)
        val hue = ((hsv.hue % 360f) + 360f) % 360f
        "${trimDecimal(hue)}°, ${trimDecimal(hslS * 100f)}%, ${trimDecimal(l * 100f)}%"
    }
}

internal fun parsePickerColor(raw: String, format: PickerColorFormat, previousHue: Float): HsvColorData? {
    if (format == PickerColorFormat.HEX) {
        val hex = normalizeThemeHex(raw) ?: return null
        return hexToHsv(hex, previousHue)
    }
    val inner = raw.trim().replace(Regex("^(?:rgb|hsl)\\(\\s*(.*?)\\s*\\)$", RegexOption.IGNORE_CASE), "$1")
    val parts = if (',' in inner) inner.split(',').map { it.trim() } else inner.split(Regex("\\s+"))
    if (parts.size != 3) return null
    val numbers = DoubleArray(3)
    for (i in 0..2) {
        val part = when {
            format == PickerColorFormat.HSL && i == 0 -> parts[i].removeSuffix("°")
            format == PickerColorFormat.HSL -> parts[i].removeSuffix("%")
            else -> parts[i]
        }
        if (!part.matches(Regex("^(?:\\d+(?:\\.\\d+)?|\\.\\d+)$"))) return null
        val n = part.toDoubleOrNull() ?: return null
        if (!n.isFinite()) return null
        numbers[i] = n
    }
    return when (format) {
        PickerColorFormat.RGB -> {
            if (numbers.any { it > 255.0 }) null
            else fromRgbUnit((numbers[0] / 255.0).toFloat(), (numbers[1] / 255.0).toFloat(), (numbers[2] / 255.0).toFloat(), previousHue)
        }
        PickerColorFormat.HSL -> {
            val (h, sPct, lPct) = numbers
            if (h > 360.0 || sPct > 100.0 || lPct > 100.0) null
            else {
                val l = lPct / 100.0
                val v = l + (sPct / 100.0) * min(l, 1.0 - l)
                val s = if (v > 0.0) 2.0 * (v - l) / v else 0.0
                HsvColorData(h.toFloat() % 360f, s.toFloat().coerceIn(0f, 1f), v.toFloat().coerceIn(0f, 1f))
            }
        }
        PickerColorFormat.HEX -> null
    }
}

internal fun captureCustomThemeFromScheme(scheme: ColorScheme): CustomThemeData {
    val accent = scheme.primaryContainer.toHexString()
    val background = scheme.background.toHexString()
    val foreground = scheme.onBackground.toHexString()
    val base = ThemeBaseColors(
        accent = accent,
        background = background,
        foreground = foreground,
        panel = scheme.surfaceVariant.toHexString(),
        field = scheme.surfaceContainerLowest.toHexString(),
        muted = scheme.onSurfaceVariant.toHexString(),
        surface = scheme.surfaceContainerHigh.toHexString(),
        soft = scheme.secondaryContainer.toHexString(),
    )
    return CustomThemeData(accent, background, foreground, base, emptyList())
}

internal data class ResolvedCustomTheme(
    val scheme: ColorScheme,
    val isDark: Boolean,
    val textAdjusted: Boolean,
    val background: Color,
    val foreground: Color,
    val primary: Color,
    val onAccent: Color,
    val inputBorder: Color,
)

internal fun resolveCustomColorScheme(saved: CustomThemeData?): ResolvedCustomTheme {
    val accentHex = normalizeThemeHex(saved?.accent) ?: DEFAULT_CUSTOM_ACCENT
    val backgroundHex = normalizeThemeHex(saved?.background) ?: DEFAULT_CUSTOM_BACKGROUND
    val rawForegroundHex = normalizeThemeHex(saved?.foreground) ?: DEFAULT_CUSTOM_FOREGROUND
    val neutral = readableHexOn(backgroundHex)
    val isDark = neutral == "#ffffff"
    val base = saved?.base?.takeIf { normalizeThemeHex(it.background) == backgroundHex }

    fun tint(weight: Double): String {
        val tinted = mixThemeHex(backgroundHex, neutral, weight)
        return if (hexContrast(neutral, tinted) >= 4.5) tinted
        else mixThemeHex(backgroundHex, readableHexOn(neutral), weight)
    }

    val panelHex = normalizeThemeHex(base?.panel) ?: tint(0.04)
    val fieldHex = normalizeThemeHex(base?.field) ?: tint(0.075)
    val softHex = normalizeThemeHex(base?.soft) ?: tint(0.10)
    val surfaceHex = normalizeThemeHex(base?.surface) ?: tint(0.16)
    val popoverHex = mixThemeHex(panelHex, if (isDark) "#ffffff" else "#000000", 0.04)
    val sidebarHex = mixThemeHex(backgroundHex, if (isDark) "#000000" else "#ffffff", 0.08)

    val surfaces = listOf(backgroundHex, panelHex, fieldHex, softHex, surfaceHex)
    val foregroundHex = readableShade(rawForegroundHex, surfaces, 4.5)
    val textAdjusted = foregroundHex != rawForegroundHex

    val mutedSeed = base
        ?.takeIf { normalizeThemeHex(it.foreground) == foregroundHex }
        ?.let { normalizeThemeHex(it.muted) }
        ?: mixThemeHex(foregroundHex, backgroundHex, 0.19)
    val mutedHex = readableShade(mutedSeed, listOf(backgroundHex, panelHex, fieldHex, softHex), 4.5)
    val borderHex = mixThemeHex(backgroundHex, foregroundHex, 0.14)
    val inputBorderHex = readableShade(mixThemeHex(fieldHex, foregroundHex, 0.38), listOf(backgroundHex, panelHex, fieldHex), 3.0)
    val primaryFillHex = readableShade(accentHex, listOf(backgroundHex, panelHex), 3.0)
    val onAccentHex = readableHexOn(primaryFillHex)
    val readablePrimaryHex = readableShade(accentHex, listOf(backgroundHex, panelHex, fieldHex), 4.5)

    val background = hexToColor(backgroundHex)
    val foreground = hexToColor(foregroundHex)
    val panel = hexToColor(panelHex)
    val field = hexToColor(fieldHex)
    val soft = hexToColor(softHex)
    val surface = hexToColor(surfaceHex)
    val popover = hexToColor(popoverHex)
    val sidebar = hexToColor(sidebarHex)
    val muted = hexToColor(mutedHex)
    val border = hexToColor(borderHex)
    val inputBorder = hexToColor(inputBorderHex)
    val primaryFill = hexToColor(primaryFillHex)
    val onAccent = hexToColor(onAccentHex)
    val readablePrimary = hexToColor(readablePrimaryHex)
    val errorColor = if (isDark) Color(0xFFFF8A8D) else Color(0xFFC10007)
    val warningColor = if (isDark) Color(0xFFFFB900) else Color(0xFF993E00)
    val tertiaryColor = if (isDark) Color(0xFFA6BDCF) else Color(0xFF087E9C)

    val ramp = listOf(sidebar, background, panel, popover, surface).sortedBy { it.luminance() }
    val baseBuilder = if (isDark) {
        darkColorScheme(inverseSurface = popover, inverseOnSurface = foreground, inversePrimary = readablePrimary)
    } else {
        lightColorScheme(inverseSurface = popover, inverseOnSurface = foreground, inversePrimary = readablePrimary)
    }
    val scheme = baseBuilder.copy(
        primary = readablePrimary,
        onPrimary = hexToColor(readableHexOn(readablePrimaryHex)),
        primaryContainer = primaryFill,
        onPrimaryContainer = onAccent,
        secondary = warningColor,
        onSecondary = hexToColor(readableHexOn(warningColor.toHexString())),
        secondaryContainer = soft,
        onSecondaryContainer = foreground,
        tertiary = tertiaryColor,
        onTertiary = hexToColor(readableHexOn(tertiaryColor.toHexString())),
        tertiaryContainer = hexToColor(mixThemeHex(tertiaryColor.toHexString(), panelHex, 0.72)),
        onTertiaryContainer = foreground,
        error = errorColor,
        onError = if (isDark) background else Color.White,
        errorContainer = hexToColor(mixThemeHex(errorColor.toHexString(), panelHex, 0.75)),
        onErrorContainer = foreground,
        background = background,
        onBackground = foreground,
        surface = background,
        onSurface = foreground,
        surfaceVariant = panel,
        onSurfaceVariant = muted,
        surfaceContainerLowest = ramp[0],
        surfaceContainerLow = ramp[1],
        surfaceContainer = ramp[2],
        surfaceContainerHigh = ramp[3],
        surfaceContainerHighest = ramp[4],
        outline = inputBorder,
        outlineVariant = border,
        inverseSurface = popover,
        inverseOnSurface = foreground,
        inversePrimary = readablePrimary,
    )
    return ResolvedCustomTheme(
        scheme = scheme,
        isDark = isDark,
        textAdjusted = textAdjusted,
        background = background,
        foreground = foreground,
        primary = primaryFill,
        onAccent = onAccent,
        inputBorder = inputBorder,
    )
}
