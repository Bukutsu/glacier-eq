package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Edit
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import kotlin.math.ln
import kotlin.math.roundToInt

@Composable
internal fun BandControls(
    band: Band, dac: Dac?, snapFrequency: Boolean = false, onChange: (Band) -> Unit,
    onBeginEdit: () -> Unit = {}, onLiveEdit: (Band) -> Unit = onChange, onEndEdit: () -> Unit = {},
    gainOnly: Boolean = false,
) {
    val snap: (Int) -> Int = { if (snapFrequency) snapToIso(it) else it }
    Column {
        ParameterControl(Parameter.Gain, band.tenthsDb, dac?.gain ?: Parameter.Gain.range,
            onChange = { onChange(band.copy(tenthsDb = it)) },
            onDragStart = onBeginEdit,
            onDragLive = { onLiveEdit(band.copy(tenthsDb = it)) },
            onDragEnd = onEndEdit)
        if (!gainOnly) { HorizontalDivider()
            ParameterControl(Parameter.Frequency, band.hz, dac?.frequency ?: Parameter.Frequency.range, logScale = true,
            onChange = { onChange(band.copy(hz = it)) },
            onDragStart = onBeginEdit,
            onDragLive = { onLiveEdit(band.copy(hz = snap(it).coerceIn(dac?.frequency ?: Parameter.Frequency.range))) },
            onDragEnd = onEndEdit)
            HorizontalDivider()
            ParameterControl(Parameter.Quality, band.hundredthsQ, dac?.quality ?: Parameter.Quality.range, logScale = true,
            onChange = { onChange(band.copy(hundredthsQ = it)) },
            onDragStart = onBeginEdit,
            onDragLive = { onLiveEdit(band.copy(hundredthsQ = it)) },
            onDragEnd = onEndEdit)
        }

    }
}

@Composable
internal fun ParameterControl(
    parameter: Parameter, ticks: Int, limits: IntRange, logScale: Boolean = false, onChange: (Int) -> Unit,
    onDragStart: () -> Unit = {}, onDragLive: (Int) -> Unit = {}, onDragEnd: () -> Unit = {},
) {
    val context = LocalContext.current
    val labelText = appString(parameter.labelRes)
    var editing by rememberSaveable { mutableStateOf(false) }
    val value = "${parameter.format(ticks)} ${parameter.unit}".trimEnd()
    fun toFraction(v: Int): Float = if (logScale) {
        (ln(v.toDouble() / limits.first) / ln(limits.last.toDouble() / limits.first)).toFloat()
    } else {
        (v - limits.first).toFloat() / (limits.last - limits.first)
    }
    fun fromFraction(fraction: Float): Int {
        val clamped = fraction.coerceIn(0f, 1f)
        return if (logScale) {
            (limits.first * (limits.last.toDouble() / limits.first).pow(clamped.toDouble())).roundToInt()
        } else {
            (limits.first + clamped * (limits.last - limits.first)).roundToInt()
        }.coerceIn(limits)
    }
    var sliderValue by remember(parameter, ticks, limits) { mutableFloatStateOf(toFraction(ticks)) }
    var dragging by remember { mutableStateOf(false) }
    val shownTicks = if (dragging) fromFraction(sliderValue) else ticks
    val shownValue = "${parameter.format(shownTicks)} ${parameter.unit}".trimEnd()
    Column(Modifier.padding(vertical = 4.dp)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp)
                .clickable(role = Role.Button, onClickLabel = appString(R.string.sem_enter_exact_value)) { editing = true },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(labelText, style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
            Text(shownValue, style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSurface)
            Spacer(Modifier.width(6.dp))
            Icon(Icons.Filled.Edit, contentDescription = null, Modifier.size(16.dp),
                tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Slider(
            value = sliderValue,
            onValueChange = { if (!dragging) { dragging = true; onDragStart() }; sliderValue = it; onDragLive(fromFraction(it)) },
            onValueChangeFinished = { dragging = false; onDragEnd() },
            valueRange = 0f..1f,
            modifier = Modifier.fillMaxWidth().semantics {
                contentDescription = resString(context, R.string.sem_parameter_slider, labelText)
                stateDescription = shownValue
            },
        )
    }
    if (editing) {
        ValueDialog(parameter, ticks, limits, onDismiss = { editing = false }) {
            onChange(it)
            editing = false
        }
    }
}

private fun Double.pow(exponent: Double): Double = java.lang.Math.pow(this, exponent)

@Composable
private fun ValueDialog(parameter: Parameter, ticks: Int, limits: IntRange, onDismiss: () -> Unit, apply: (Int) -> Unit) {
    var input by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        val text = parameter.format(ticks)
        mutableStateOf(TextFieldValue(text, TextRange(0, text.length)))
    }
    val parsed = parameter.parse(input.text, limits)
    val focus = remember { FocusRequester() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(appString(R.string.sem_edit_parameter, appString(parameter.labelRes).lowercase())) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                OutlinedTextField(
                    value = input,
                    onValueChange = { input = it },
                    modifier = Modifier.focusRequester(focus),
                    label = { Text(appString(parameter.labelRes)) },
                    suffix = { Text(parameter.unit) },
                    keyboardOptions = KeyboardOptions(keyboardType =
                        if (parameter.scale == 0) KeyboardType.Number else KeyboardType.Decimal),
                    singleLine = true,
                    isError = parsed == null,
                    supportingText = {
                        Text("${parameter.format(limits.first)} to " +
                            "${parameter.format(limits.last)}, step ${parameter.format(1)}")
                    },
                )
                if (parameter == Parameter.Gain) {
                    TextButton(onClick = {
                        val text = if (input.text.startsWith("-")) input.text.drop(1) else "-${input.text}"
                        input = TextFieldValue(text, TextRange(text.length))
                    }) { Text(appString(R.string.change_sign)) }
                }
            }
            LaunchedEffect(focus) { focus.requestFocus() }
        },
        confirmButton = {
            TextButton(enabled = parsed != null, onClick = { parsed?.let(apply) }) { Text(appString(R.string.apply)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}
