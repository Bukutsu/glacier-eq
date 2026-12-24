package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Composable
internal fun CustomThemeEditor(
    value: CustomThemeData,
    onChange: (CustomThemeData) -> Unit,
) {
    val resolved = remember(value) { resolveCustomColorScheme(value) }
    var editingRole by remember { mutableStateOf<CustomColorRole?>(null) }

    AppCard {
        SettingRow(appString(R.string.custom_theme_quick_palettes)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                quickThemePalettes.forEach { palette ->
                    val selected = palette.accent == value.accent && palette.background == value.background &&
                        palette.foreground == value.foreground
                    PaletteTile(palette, selected) {
                        onChange(
                            value.copy(
                                accent = palette.accent, background = palette.background, foreground = palette.foreground,
                            ),
                        )
                    }
                }
                AppIconButton(
                    "undo-2", appString(R.string.custom_theme_reset), { onChange(value.resetToBase()) },
                    Modifier.offset(x = 12.dp),
                )
            }
        }

        CustomColorRole.entries.forEach { role ->
            CustomColorFieldRow(
                role = role,
                colorHex = value.colorFor(role),
                onOpenPicker = { editingRole = role },
                onCommitHex = { hex ->
                    value.withRole(role, hex)?.let(onChange)
                },
            )
        }

        if (resolved.textAdjusted) {
            Text(
                appString(R.string.custom_theme_low_contrast),
                Modifier.padding(vertical = 12.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    editingRole?.let { role ->
        ColorPickerDialog(
            role = role,
            initialHex = value.colorFor(role),
            recent = value.recent,
            onDismiss = { editingRole = null },
            onApply = { hex ->
                value.withRole(role, hex)?.let(onChange)
                editingRole = null
            },
        )
    }
}

/** A palette as a small sample of itself: its text and accent on its background. */
@Composable
private fun PaletteTile(palette: QuickThemePalette, selected: Boolean, onClick: () -> Unit) {
    val name = appString(palette.labelRes)
    val ring = if (selected) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.14f)
    Box(
        Modifier.size(40.dp, TOUCH_HEIGHT).clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier.size(34.dp, 28.dp).clip(RoundedCornerShape(6.dp)).background(hexToColor(palette.background))
                .border(if (selected) 2.dp else 1.dp, ring, RoundedCornerShape(6.dp)).padding(horizontal = 7.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
        ) {
            Box(Modifier.fillMaxWidth().height(3.dp).background(hexToColor(palette.foreground), RoundedCornerShape(2.dp)))
            Box(Modifier.fillMaxWidth(0.6f).height(3.dp).background(hexToColor(palette.accent), RoundedCornerShape(2.dp)))
        }
    }
}

@Composable
private fun CustomColorFieldRow(
    role: CustomColorRole,
    colorHex: String,
    onOpenPicker: () -> Unit,
    onCommitHex: (String) -> Unit,
) {
    val context = LocalContext.current
    val focusManager = LocalFocusManager.current
    val label = appString(role.labelRes)
    var draft by remember(colorHex) { mutableStateOf(colorHex.uppercase()) }
    var invalid by remember(colorHex) { mutableStateOf(false) }

    fun commit() {
        val norm = normalizeThemeHex(draft)
        if (norm == null) {
            invalid = true
        } else {
            invalid = false
            draft = norm.uppercase()
            if (norm != colorHex) onCommitHex(norm)
        }
    }

    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Text(label, style = MaterialTheme.typography.labelLarge)
                HelpIcon(appString(role.descRes))
            }
            Surface(
                shape = RoundedCornerShape(8.dp),
                color = LocalGlacierColors.current.field,
                border = BorderStroke(
                    1.dp,
                    if (invalid) MaterialTheme.colorScheme.error else Color.Transparent,
                ),
            ) {
                Row(
                    Modifier
                        .height(38.dp)
                        .clip(RoundedCornerShape(8.dp)),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        Modifier
                            .width(44.dp)
                            .fillMaxHeight()
                            .background(hexToColor(colorHex))
                            .border(
                                width = 1.dp,
                                color = if (isDarkThemeSwatch(colorHex)) Color.White.copy(alpha = 0.28f)
                                else Color.Transparent,
                                shape = RoundedCornerShape(topStart = 8.dp, bottomStart = 8.dp),
                            )
                            .clickable(onClick = onOpenPicker)
                            .semantics {
                                contentDescription = resString(context, R.string.custom_theme_choose_color, label)
                            },
                    )
                    BasicTextField(
                        value = draft,
                        onValueChange = {
                            if (it.length <= 7) {
                                draft = it
                                invalid = false
                            }
                        },
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodySmall.tabular.copy(
                            color = MaterialTheme.colorScheme.onSurface,
                        ),
                        cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.Characters,
                            imeAction = ImeAction.Done,
                        ),
                        keyboardActions = KeyboardActions(onDone = {
                            commit()
                            focusManager.clearFocus()
                        }),
                        modifier = Modifier
                            .width(86.dp)
                            .padding(horizontal = 8.dp)
                            .onFocusChanged { state ->
                                if (!state.isFocused && draft.uppercase() != colorHex.uppercase()) {
                                    commit()
                                }
                            },
                    )
                }
            }
        }
        if (invalid) {
            Text(
                appString(R.string.custom_theme_invalid_hex),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.fillMaxWidth(),
                textAlign = TextAlign.End,
            )
        }
    }
}

@Composable
internal fun ColorPickerDialog(
    role: CustomColorRole,
    initialHex: String,
    recent: List<String>,
    onDismiss: () -> Unit,
    onApply: (String) -> Unit,
) {
    val context = LocalContext.current
    var draft by remember(initialHex) { mutableStateOf(hexToHsv(initialHex)) }
    var format by remember { mutableStateOf(PickerColorFormat.HEX) }
    var formatMenu by remember { mutableStateOf(false) }
    var inputText by remember { mutableStateOf<String?>(null) }
    val validInput = inputText == null || parsePickerColor(inputText!!, format, draft.hue) != null
    val previewHex = remember(draft) { hsvToHex(draft) }
    val swatches = remember(role) { swatchesForRole(role) }

    fun updateDraft(next: HsvColorData) {
        draft = next
        inputText = null
    }

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = LocalGlacierColors.current.popover,
            modifier = Modifier
                .fillMaxWidth(0.94f)
                .widthIn(max = 420.dp)
                .padding(vertical = 16.dp),
        ) {
            Column(
                Modifier
                    .verticalScroll(rememberScrollState())
                    .padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        appString(role.labelRes),
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    AppIconButton("x", appString(R.string.close), onDismiss)
                }

                // 18 muted quick swatches (3 rows × 6).
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        appString(R.string.custom_theme_quick_colors),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    swatches.chunked(6).forEach { row ->
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            row.forEach { hex ->
                                val selected = hex == previewHex
                                PickerSwatch(
                                    hex = hex,
                                    selected = selected,
                                    modifier = Modifier.weight(1f).height(30.dp),
                                    onClick = { updateDraft(hexToHsv(hex, draft.hue)) },
                                )
                            }
                        }
                    }
                }

                // Saturation & brightness plane.
                val pureHue = remember(draft.hue) {
                    hexToColor(hsvToHex(HsvColorData(draft.hue, 1f, 1f)))
                }
                val planeDesc = resString(
                    context,
                    R.string.custom_theme_color_plane_values,
                    (draft.saturation * 100f).toInt(),
                    (draft.brightness * 100f).toInt(),
                )
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(176.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .semantics { contentDescription = planeDesc }
                        .pointerInput(draft.hue) {
                            detectTapGestures { offset ->
                                val s = (offset.x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f)
                                val v = (1f - offset.y / size.height.coerceAtLeast(1)).coerceIn(0f, 1f)
                                updateDraft(draft.copy(saturation = s, brightness = v))
                            }
                        }
                        .pointerInput(draft.hue) {
                            detectDragGestures { change, _ ->
                                change.consume()
                                val s = (change.position.x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f)
                                val v = (1f - change.position.y / size.height.coerceAtLeast(1)).coerceIn(0f, 1f)
                                updateDraft(draft.copy(saturation = s, brightness = v))
                            }
                        },
                ) {
                    Canvas(Modifier.fillMaxSize()) {
                        drawRect(color = pureHue)
                        drawRect(brush = Brush.horizontalGradient(listOf(Color.White, Color.Transparent)))
                        drawRect(brush = Brush.verticalGradient(listOf(Color.Transparent, Color.Black)))
                        drawRoundRect(
                            color = Color.White.copy(alpha = 0.25f),
                            cornerRadius = CornerRadius(8.dp.toPx()),
                            style = Stroke(width = 1.dp.toPx()),
                        )
                        val cx = draft.saturation * size.width
                        val cy = (1f - draft.brightness) * size.height
                        drawCircle(Color.Black, radius = 9.dp.toPx(), center = Offset(cx, cy))
                        drawCircle(hexToColor(previewHex), radius = 7.dp.toPx(), center = Offset(cx, cy))
                        drawCircle(Color.White, radius = 7.dp.toPx(), center = Offset(cx, cy), style = Stroke(width = 2.dp.toPx()))
                    }
                }

                // Hue bar.
                val hueStops = remember {
                    List(7) { i -> hexToColor(hsvToHex(HsvColorData(i * 60f, 1f, 1f))) }
                }
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(22.dp)
                        .semantics { contentDescription = resString(context, R.string.custom_theme_hue) }
                        .pointerInput(Unit) {
                            detectTapGestures { offset ->
                                val h = (offset.x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f) * 360f
                                updateDraft(draft.copy(hue = h))
                            }
                        }
                        .pointerInput(Unit) {
                            detectDragGestures { change, _ ->
                                change.consume()
                                val h = (change.position.x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f) * 360f
                                updateDraft(draft.copy(hue = h))
                            }
                        },
                ) {
                    Canvas(Modifier.fillMaxSize()) {
                        val barH = 12.dp.toPx()
                        val top = (size.height - barH) / 2f
                        drawRoundRect(
                            brush = Brush.horizontalGradient(hueStops),
                            topLeft = Offset(0f, top),
                            size = Size(size.width, barH),
                            cornerRadius = CornerRadius(barH / 2f),
                        )
                        val tx = (((draft.hue % 360f) + 360f) % 360f) / 360f * size.width
                        val cy = size.height / 2f
                        drawCircle(Color.Black, radius = 9.dp.toPx(), center = Offset(tx, cy))
                        drawCircle(pureHue, radius = 7.dp.toPx(), center = Offset(tx, cy))
                        drawCircle(Color.White, radius = 7.dp.toPx(), center = Offset(tx, cy), style = Stroke(width = 2.dp.toPx()))
                    }
                }

                // Current vs New comparison + Format/Value field.
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Column(Modifier.width(124.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .height(36.dp)
                                .clip(RoundedCornerShape(8.dp))
                                .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(8.dp)),
                        ) {
                            Box(Modifier.weight(1f).fillMaxHeight().background(hexToColor(initialHex)))
                            Box(Modifier.weight(1f).fillMaxHeight().background(hexToColor(previewHex)))
                        }
                        Row(Modifier.fillMaxWidth()) {
                            Text(
                                appString(R.string.custom_theme_current_color),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.weight(1f),
                            )
                            Text(
                                appString(R.string.custom_theme_new_color),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }

                    Surface(
                        shape = RoundedCornerShape(8.dp),
                        color = LocalGlacierColors.current.field,
                        border = BorderStroke(
                            1.dp,
                            if (!validInput) MaterialTheme.colorScheme.error else Color.Transparent,
                        ),
                        modifier = Modifier.weight(1f).height(36.dp),
                    ) {
                        Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                            Box {
                                Row(
                                    Modifier
                                        .fillMaxHeight()
                                        .clickable { formatMenu = true }
                                        .padding(start = 10.dp, end = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        format.label,
                                        style = MaterialTheme.typography.labelMedium,
                                        color = MaterialTheme.colorScheme.onSurface,
                                    )
                                    AppIcon("chevron-down", size = 14.dp)
                                }
                                AppMenu(expanded = formatMenu, onDismissRequest = { formatMenu = false }) {
                                    PickerColorFormat.entries.forEach { option ->
                                        DropdownMenuItem(
                                            text = { Text(option.label) },
                                            onClick = {
                                                format = option
                                                inputText = null
                                                formatMenu = false
                                            },
                                        )
                                    }
                                }
                            }
                            BasicTextField(
                                value = inputText ?: formatPickerColor(draft, format),
                                onValueChange = { raw ->
                                    val limit = if (format == PickerColorFormat.HEX) 7 else 40
                                    if (raw.length <= limit) {
                                        inputText = raw
                                        parsePickerColor(raw, format, draft.hue)?.let { draft = it }
                                    }
                                },
                                singleLine = true,
                                textStyle = MaterialTheme.typography.bodySmall.tabular.copy(
                                    color = MaterialTheme.colorScheme.onSurface,
                                ),
                                cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                                keyboardOptions = KeyboardOptions(
                                    capitalization = KeyboardCapitalization.Characters,
                                    imeAction = ImeAction.Done,
                                ),
                                modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                            )
                        }
                    }
                }

                if (!validInput) {
                    Text(
                        appString(R.string.custom_theme_invalid_color),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }

                if (recent.isNotEmpty()) {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            appString(R.string.custom_theme_recent),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            recent.forEach { hex ->
                                PickerSwatch(
                                    hex = hex,
                                    selected = hex == previewHex,
                                    modifier = Modifier.weight(1f).height(28.dp),
                                    onClick = { updateDraft(hexToHsv(hex, draft.hue)) },
                                )
                            }
                        }
                    }
                }

                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SecondaryButton(onClick = onDismiss) { Text(appString(R.string.cancel)) }
                    Spacer(Modifier.width(8.dp))
                    PrimaryButton(
                        enabled = validInput,
                        onClick = { onApply(previewHex) },
                    ) { Text(appString(R.string.confirm)) }
                }
            }
        }
    }
}

@Composable
private fun PickerSwatch(
    hex: String,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val outline = when {
        selected -> MaterialTheme.colorScheme.primary
        isDarkThemeSwatch(hex) -> Color.White.copy(alpha = 0.34f)
        else -> MaterialTheme.colorScheme.outlineVariant
    }
    Box(
        modifier
            .clip(RoundedCornerShape(6.dp))
            .background(hexToColor(hex))
            .border(if (selected) 2.dp else 1.dp, outline, RoundedCornerShape(6.dp))
            .clickable(onClick = onClick)
            .semantics { contentDescription = hex.uppercase() },
        contentAlignment = Alignment.Center,
    ) {
        if (selected) {
            AppIcon("check", size = 16.dp, tint = hexToColor(readableHexOn(hex)))
        }
    }
}
