package com.bukutsu.glaciereq.dev

import android.content.res.AssetManager
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

// The desktop's building blocks (src-gpui/src/ui.rs) in Compose. Same shapes,
// colors and icons; touch targets are at least 44 dp.

internal val CONTROL_HEIGHT = 40.dp
internal val TOUCH_HEIGHT = 44.dp

private val iconPath = Regex("""\bd="([^"]+)"""")
private val iconCache = mutableMapOf<String, ImageVector>()

/** One of the Phosphor drawings the desktop ships: a single path on a 256 grid. */
private fun phosphor(assets: AssetManager, name: String): ImageVector = iconCache.getOrPut(name) {
    val svg = assets.open("icons/$name.svg").bufferedReader().use { it.readText() }
    val path = checkNotNull(iconPath.find(svg)) { "Icon $name has no path" }.groupValues[1]
    ImageVector.Builder(name, 24.dp, 24.dp, 256f, 256f)
        .addPath(PathParser().parsePathString(path).toNodes(), fill = SolidColor(Color.Black))
        .build()
}

@Composable
internal fun AppIcon(
    name: String, modifier: Modifier = Modifier, size: Dp = 18.dp, tint: Color = LocalContentColor.current,
) {
    val assets = LocalContext.current.assets
    Icon(phosphor(assets, name), contentDescription = null, modifier = modifier.size(size), tint = tint)
}

// Buttons

@Composable
private fun AppButton(
    onClick: () -> Unit, modifier: Modifier, enabled: Boolean, fill: Color, content: Color,
    body: @Composable RowScope.() -> Unit,
) {
    Button(
        onClick = onClick,
        enabled = enabled,
        shape = MaterialTheme.shapes.small,
        colors = ButtonDefaults.buttonColors(
            containerColor = fill, contentColor = content,
            disabledContainerColor = fill, disabledContentColor = content,
        ),
        contentPadding = PaddingValues(horizontal = 14.dp),
        modifier = modifier.height(CONTROL_HEIGHT).alpha(if (enabled) 1f else 0.4f),
        content = body,
    )
}

@Composable
internal fun PrimaryButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) = AppButton(
    onClick, modifier, enabled, MaterialTheme.colorScheme.primaryContainer,
    MaterialTheme.colorScheme.onPrimaryContainer, content,
)

@Composable
internal fun SecondaryButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) = AppButton(
    onClick, modifier, enabled, LocalGlacierColors.current.field, MaterialTheme.colorScheme.onSurface, content,
)

@Composable
internal fun GhostButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) = AppButton(onClick, modifier, enabled, Color.Transparent, MaterialTheme.colorScheme.onSurface, content)

@Composable
internal fun DangerButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) = AppButton(
    onClick, modifier, enabled, MaterialTheme.colorScheme.error, MaterialTheme.colorScheme.onError, content,
)

/** An icon and its label, for the inside of a button. */
@Composable
internal fun IconLabel(icon: String, label: String) {
    AppIcon(icon)
    Spacer(Modifier.width(8.dp))
    Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
internal fun AppIconButton(
    icon: String, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    primary: Boolean = false,
) {
    val colors = MaterialTheme.colorScheme
    Box(
        modifier.size(TOUCH_HEIGHT)
            .alpha(if (enabled) 1f else 0.35f)
            .clip(MaterialTheme.shapes.small)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        if (primary) {
            Box(
                Modifier.size(CONTROL_HEIGHT).background(colors.primaryContainer, MaterialTheme.shapes.small),
                contentAlignment = Alignment.Center,
            ) { AppIcon(icon, size = 20.dp, tint = colors.onPrimaryContainer) }
        } else {
            AppIcon(icon, size = 20.dp, tint = colors.onSurface)
        }
    }
}

// Values

/** The desktop slider: a thin track, a white thumb, and a mark where the value is zero. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AppSlider(
    value: Float, onValueChange: (Float) -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    onValueChangeFinished: (() -> Unit)? = null, valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
    steps: Int = 0, zeroAt: Float? = null,
) {
    val curve = LocalGlacierColors.current.curve
    val mark = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f)
    Slider(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.alpha(if (enabled) 1f else 0.4f),
        enabled = enabled,
        onValueChangeFinished = onValueChangeFinished,
        steps = steps,
        valueRange = valueRange,
        thumb = { Box(Modifier.size(20.dp).shadow(2.dp, CircleShape).background(Color.White, CircleShape)) },
        track = { state ->
            Canvas(Modifier.fillMaxWidth().height(12.dp)) {
                val height = 6.dp.toPx()
                val top = (size.height - height) / 2
                val span = state.valueRange.endInclusive - state.valueRange.start
                val fraction = ((state.value - state.valueRange.start) / span).coerceIn(0f, 1f)
                val radius = CornerRadius(height / 2)
                drawRoundRect(curve.copy(alpha = 0.22f), Offset(0f, top), Size(size.width, height), radius)
                drawRoundRect(curve, Offset(0f, top), Size(size.width * fraction, height), radius)
                zeroAt?.let {
                    val x = size.width * it - 1.dp.toPx()
                    drawRoundRect(mark, Offset(x, 0f), Size(2.dp.toPx(), size.height), CornerRadius(1.dp.toPx()))
                }
            }
        },
    )
}

/** Without onChange the switch only shows a state its row controls. */
@Composable
internal fun AppSwitch(
    checked: Boolean, onChange: ((Boolean) -> Unit)? = null, modifier: Modifier = Modifier, enabled: Boolean = true,
) {
    val colors = MaterialTheme.colorScheme
    val track by animateColorAsState(
        if (checked) colors.primaryContainer else colors.onSurface.copy(alpha = 0.2f), label = "switch track",
    )
    val offset by animateDpAsState(if (checked) 18.dp else 0.dp, label = "switch thumb")
    val toggle = if (onChange == null) Modifier else {
        Modifier.minimumInteractiveComponentSize()
            .toggleable(checked, enabled = enabled, role = Role.Switch, onValueChange = onChange)
    }
    Box(
        modifier.then(toggle).size(42.dp, 24.dp).alpha(if (enabled) 1f else 0.4f)
            .background(track, CircleShape).padding(2.dp),
    ) {
        Box(Modifier.offset(x = offset).size(20.dp).background(Color.White, CircleShape))
    }
}

/** Mutually exclusive options side by side. */
@Composable
internal fun Segmented(
    options: List<String>, selectedIndex: Int, onSelect: (Int) -> Unit, modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val glacier = LocalGlacierColors.current
    val colors = MaterialTheme.colorScheme
    Row(
        modifier.selectableGroup().alpha(if (enabled) 1f else 0.4f)
            .background(glacier.field, MaterialTheme.shapes.small).padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        options.forEachIndexed { index, option ->
            val chosen = index == selectedIndex
            Box(
                Modifier.height(36.dp).clip(RoundedCornerShape(5.dp))
                    .background(if (chosen) glacier.chosenSegment else Color.Transparent)
                    .selectable(chosen, enabled = enabled, role = Role.RadioButton) { onSelect(index) }
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    option, style = MaterialTheme.typography.bodySmall, maxLines = 1,
                    color = if (chosen) colors.onSurface else colors.onSurfaceVariant,
                )
            }
        }
    }
}

/** Page sections, one of them shown. */
@Composable
internal fun PageTabs(options: List<String>, selectedIndex: Int, onSelect: (Int) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.selectableGroup().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        options.forEachIndexed { index, option ->
            val chosen = index == selectedIndex
            Box(
                Modifier.height(TOUCH_HEIGHT).padding(vertical = 3.dp).clip(MaterialTheme.shapes.small)
                    .background(if (chosen) LocalGlacierColors.current.selected else Color.Transparent)
                    .selectable(chosen, role = Role.Tab) { onSelect(index) }
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    option, style = MaterialTheme.typography.labelLarge, maxLines = 1,
                    color = if (chosen) colors.onSurface else colors.onSurfaceVariant,
                )
            }
        }
    }
}

/** A dropdown. A selectedIndex outside the options shows the placeholder. */
@Composable
internal fun SelectField(
    label: String, options: List<String>, selectedIndex: Int, onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier, enabled: Boolean = true, placeholder: String = "",
) {
    var open by remember { mutableStateOf(false) }
    val shown = options.getOrNull(selectedIndex)
    Box(modifier) {
        ValueField(
            onClick = { open = true }, label = label, enabled = enabled, modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                shown ?: placeholder, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium,
                color = if (shown == null) MaterialTheme.colorScheme.onSurfaceVariant
                else MaterialTheme.colorScheme.onSurface,
            )
            Spacer(Modifier.width(8.dp))
            AppIcon("chevron-down", size = 16.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        AppMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEachIndexed { index, option ->
                DropdownMenuItem(
                    text = { Text(option) },
                    trailingIcon = if (index == selectedIndex) ({ AppIcon("check", size = 16.dp) }) else null,
                    onClick = { open = false; onSelect(index) },
                )
            }
        }
    }
}

/** A filled box that opens something when tapped. */
@Composable
internal fun ValueField(
    onClick: () -> Unit, label: String, modifier: Modifier = Modifier, enabled: Boolean = true,
    onClickLabel: String? = null, content: @Composable RowScope.() -> Unit,
) {
    Row(
        modifier.height(CONTROL_HEIGHT).alpha(if (enabled) 1f else 0.4f).clip(MaterialTheme.shapes.small)
            .background(LocalGlacierColors.current.field)
            .clickable(enabled = enabled, role = Role.Button, onClickLabel = onClickLabel, onClick = onClick)
            .semantics { contentDescription = label }
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

@Composable
internal fun AppMenu(expanded: Boolean, onDismissRequest: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    DropdownMenu(
        expanded = expanded, onDismissRequest = onDismissRequest, shape = MaterialTheme.shapes.medium,
        containerColor = LocalGlacierColors.current.popover, content = content,
    )
}

@Composable
internal fun AppDialog(
    onDismissRequest: () -> Unit, confirmButton: @Composable () -> Unit,
    dismissButton: (@Composable () -> Unit)? = null, title: @Composable () -> Unit, text: @Composable () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismissRequest, confirmButton = confirmButton, dismissButton = dismissButton,
        title = title, text = text, containerColor = LocalGlacierColors.current.popover, tonalElevation = 0.dp,
    )
}

/** Colors of the text fields in dialogs: filled, with an outline only for focus and errors. */
@Composable
internal fun fieldColors(): TextFieldColors {
    val field = LocalGlacierColors.current.field
    return OutlinedTextFieldDefaults.colors(
        focusedContainerColor = field, unfocusedContainerColor = field, errorContainerColor = field,
        unfocusedBorderColor = Color.Transparent,
    )
}

@Composable
internal fun SearchField(
    value: String, onValueChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val colors = MaterialTheme.colorScheme
    BasicTextField(
        value = value, onValueChange = onValueChange, singleLine = true, enabled = enabled,
        textStyle = MaterialTheme.typography.bodyMedium.copy(color = colors.onSurface),
        cursorBrush = SolidColor(colors.onSurface),
        modifier = modifier.semantics { contentDescription = placeholder },
        decorationBox = { input ->
            Row(
                Modifier.fillMaxWidth().height(TOUCH_HEIGHT)
                    .background(LocalGlacierColors.current.field, MaterialTheme.shapes.small)
                    .padding(start = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                AppIcon("search", tint = colors.onSurfaceVariant)
                Spacer(Modifier.width(10.dp))
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) {
                        Text(placeholder, color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    input()
                }
                if (value.isNotEmpty()) {
                    AppIconButton("x", appString(R.string.clear_search), { onValueChange("") })
                }
            }
        },
    )
}

// Layout

/** Stacks its children with a line between them. Children that take no room get no line. */
@Composable
internal fun DividedColumn(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val line = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.07f)
    var lines by remember { mutableStateOf(emptyList<Int>()) }
    Layout(
        content,
        modifier.drawBehind {
            lines.forEach { drawRect(line, Offset(0f, it.toFloat()), Size(size.width, 1.dp.toPx())) }
        },
    ) { measurables, constraints ->
        val rows = measurables.map { it.measure(constraints.copy(minHeight = 0)) }
        val tops = rows.runningFold(0) { top, row -> top + row.height }
        lines = rows.indices.filter { rows[it].height > 0 && tops[it] > 0 }.map { tops[it] }
        layout(constraints.maxWidth, tops.last()) {
            rows.forEachIndexed { index, row -> row.place(0, tops[index]) }
        }
    }
}

/** Rows that belong together. */
@Composable
internal fun AppCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    DividedColumn(
        modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).background(LocalGlacierColors.current.card)
            .padding(horizontal = 16.dp),
        content,
    )
}

/** The panel for what is selected or being set up: a card on phones, a side panel on wide windows. */
@Composable
internal fun Inspector(wide: Boolean, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val shape = if (wide) RoundedCornerShape(0.dp) else MaterialTheme.shapes.medium
    Column(modifier.clip(shape).background(LocalGlacierColors.current.sidebar), content = content)
}

internal val INSPECTOR_WIDTH = 348.dp

/** One line of a card: what it is on the left, a control on the right. */
@Composable
internal fun SettingRow(
    title: String, modifier: Modifier = Modifier, help: String? = null, note: String? = null,
    titleColor: Color = MaterialTheme.colorScheme.onSurface, control: @Composable () -> Unit = {},
) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 56.dp).padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.labelLarge, color = titleColor)
                if (help != null) HelpIcon(help)
            }
            if (note != null) {
                Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Spacer(Modifier.width(12.dp))
        control()
    }
}

/** A row that leads somewhere. */
@Composable
internal fun LinkRow(title: String, note: String? = null, external: Boolean = false, onClick: () -> Unit) {
    SettingRow(title, Modifier.clickable(role = Role.Button, onClick = onClick), note = note) {
        AppIcon(
            if (external) "external-link" else "chevron-right", size = 16.dp,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Explains its neighbor when tapped. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HelpIcon(text: String) {
    val state = rememberTooltipState(isPersistent = true)
    val scope = rememberCoroutineScope()
    TooltipBox(
        positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = {
            PlainTooltip(
                containerColor = LocalGlacierColors.current.popover,
                contentColor = MaterialTheme.colorScheme.onSurface, shape = MaterialTheme.shapes.small,
                modifier = Modifier.widthIn(max = 300.dp),
            ) { Text(text, Modifier.padding(6.dp), style = MaterialTheme.typography.bodySmall) }
        },
        state = state,
    ) {
        Box(
            Modifier.size(36.dp).clip(CircleShape)
                .clickable(role = Role.Button) { scope.launch { state.show() } }
                .semantics { contentDescription = text },
            contentAlignment = Alignment.Center,
        ) { AppIcon("info", size = 16.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}

/** A short state next to a name. */
@Composable
internal fun Badge(text: String, color: Color = MaterialTheme.colorScheme.secondary) {
    Text(
        text, style = MaterialTheme.typography.labelMedium, color = color, maxLines = 1,
        modifier = Modifier.background(color.copy(alpha = 0.12f), RoundedCornerShape(6.dp))
            .padding(horizontal = 7.dp, vertical = 2.dp),
    )
}

/** Facts, one per line. */
@Composable
internal fun Facts(rows: List<Pair<String, String>>) {
    AppCard {
        rows.forEach { (label, value) ->
            Row(
                Modifier.fillMaxWidth().heightIn(min = 44.dp).padding(vertical = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(label, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(value, Modifier.weight(1f), textAlign = TextAlign.End)
            }
        }
    }
}

@Composable
internal fun Heading(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier.semantics { heading() }, style = MaterialTheme.typography.labelLarge)
}

/** What a page shows when there is nothing to work on. */
@Composable
internal fun EmptyState(
    icon: String, title: String, modifier: Modifier = Modifier, body: String? = null,
    actions: @Composable () -> Unit = {},
) {
    Column(
        modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.size(48.dp).background(LocalGlacierColors.current.field, RoundedCornerShape(14.dp)),
            contentAlignment = Alignment.Center,
        ) { AppIcon(icon, size = 24.dp) }
        Text(title, style = MaterialTheme.typography.titleSmall, textAlign = TextAlign.Center)
        if (body != null) {
            Text(
                body, Modifier.widthIn(max = 320.dp), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
            )
        }
        actions()
    }
}

/** The column of a page that is read rather than worked on. */
@Composable
internal fun ReadingColumn(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(horizontal = 16.dp).padding(top = 4.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp), content = content,
        )
    }
}

/** A full-screen page opened from another, with a way back. */
@Composable
internal fun SubPage(
    title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    androidx.activity.compose.BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Row(
            Modifier.fillMaxWidth().height(HEADER_HEIGHT).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AppIconButton("caret-left", appString(R.string.sem_back), onBack)
            Text(title, Modifier.weight(1f).semantics { heading() }, style = MaterialTheme.typography.titleMedium, maxLines = 1)
            actions()
        }
        content()
    }
}

internal val HEADER_HEIGHT = 52.dp
