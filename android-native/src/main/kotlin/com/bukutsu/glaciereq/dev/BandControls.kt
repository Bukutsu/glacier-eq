package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt

@Composable
internal fun BandControls(
    band: Band, dac: Dac?, snapFrequency: Boolean, onChange: (Band) -> Unit,
    onBeginEdit: () -> Unit, onLiveEdit: (Band) -> Unit, onEndEdit: () -> Unit,
) {
    val frequency = dac?.frequency ?: Parameter.Frequency.range
    ParameterRow(
        Parameter.Frequency, band.hz, frequency, logScale = true,
        onChange = { onChange(band.copy(hz = it)) }, onDragStart = onBeginEdit, onDragEnd = onEndEdit,
        onDragLive = { onLiveEdit(band.copy(hz = (if (snapFrequency) snapToIso(it) else it).coerceIn(frequency))) },
    )
    ParameterRow(
        Parameter.Gain, band.tenthsDb, dac?.gain ?: Parameter.Gain.range,
        onChange = { onChange(band.copy(tenthsDb = it)) }, onDragStart = onBeginEdit, onDragEnd = onEndEdit,
        onDragLive = { onLiveEdit(band.copy(tenthsDb = it)) },
    )
    ParameterRow(
        Parameter.Quality, band.hundredthsQ, dac?.quality ?: Parameter.Quality.range, logScale = true,
        onChange = { onChange(band.copy(hundredthsQ = it)) }, onDragStart = onBeginEdit, onDragEnd = onEndEdit,
        onDragLive = { onLiveEdit(band.copy(hundredthsQ = it)) },
    )
}

@Composable
internal fun ParameterLabel(text: String) {
    Text(
        text, Modifier.width(76.dp), style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
    )
}

/** One line per value: its name, a slider, and the number, which opens a dialog to type it. */
@Composable
internal fun ParameterRow(
    parameter: Parameter, ticks: Int, limits: IntRange, onChange: (Int) -> Unit, onDragStart: () -> Unit,
    onDragLive: (Int) -> Unit, onDragEnd: () -> Unit, modifier: Modifier = Modifier, logScale: Boolean = false,
    label: String = appString(parameter.labelRes), sliderEnabled: Boolean = true,
    valueDialog: @Composable (onDismiss: () -> Unit) -> Unit = { dismiss ->
        ValueDialog(parameter, ticks, limits, dismiss) { onChange(it); dismiss() }
    },
) {
    val context = LocalContext.current
    var editing by rememberSaveable { mutableStateOf(false) }
    fun toFraction(value: Int): Float = if (logScale) {
        (ln(value.toDouble() / limits.first) / ln(limits.last.toDouble() / limits.first)).toFloat()
    } else {
        (value - limits.first).toFloat() / (limits.last - limits.first)
    }
    fun fromFraction(fraction: Float): Int = if (logScale) {
        (limits.first * (limits.last.toDouble() / limits.first).pow(fraction.toDouble())).roundToInt()
    } else {
        (limits.first + fraction * (limits.last - limits.first)).roundToInt()
    }.coerceIn(limits)

    var position by remember(parameter, ticks, limits) { mutableFloatStateOf(toFraction(ticks)) }
    var dragging by remember { mutableStateOf(false) }
    val value = parameter.format(ticks)
    val described = "$value ${parameter.unit}".trimEnd()
    Row(modifier.fillMaxWidth().height(TOUCH_HEIGHT), verticalAlignment = Alignment.CenterVertically) {
        ParameterLabel(label)
        AppSlider(
            value = position,
            onValueChange = {
                if (!dragging) { dragging = true; onDragStart() }
                position = it
                onDragLive(fromFraction(it))
            },
            onValueChangeFinished = { dragging = false; onDragEnd() },
            enabled = sliderEnabled,
            zeroAt = if (parameter == Parameter.Gain) toFraction(0) else null,
            modifier = Modifier.weight(1f).semantics {
                contentDescription = resString(context, R.string.sem_parameter_slider, label)
                stateDescription = described
            },
        )
        Spacer(Modifier.width(12.dp))
        ValueField(
            onClick = { editing = true }, label = "$label, $described", modifier = Modifier.width(88.dp),
            onClickLabel = appString(R.string.sem_enter_exact_value),
        ) {
            Text(
                value, Modifier.weight(1f), textAlign = TextAlign.End, maxLines = 1,
                style = MaterialTheme.typography.bodySmall.tabular,
            )
            if (parameter.unit.isNotEmpty()) {
                Spacer(Modifier.width(4.dp))
                Text(
                    parameter.unit, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
    if (editing) valueDialog { editing = false }
}

@Composable
internal fun ValueDialog(
    parameter: Parameter, ticks: Int, limits: IntRange, onDismiss: () -> Unit,
    label: String = appString(parameter.labelRes), step: Int = 1, apply: (Int) -> Unit,
) {
    var input by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        val text = parameter.format(ticks)
        mutableStateOf(TextFieldValue(text, TextRange(0, text.length)))
    }
    val parsed = parameter.parse(input.text, limits)
    val focus = remember { FocusRequester() }
    AppDialog(
        onDismissRequest = onDismiss,
        title = { Text(appString(R.string.sem_edit_parameter, label)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                OutlinedTextField(
                    colors = fieldColors(),
                    value = input,
                    onValueChange = { input = it },
                    modifier = Modifier.focusRequester(focus),
                    label = { Text(label) },
                    suffix = { Text(parameter.unit) },
                    keyboardOptions = KeyboardOptions(keyboardType =
                        if (parameter.scale == 0) KeyboardType.Number else KeyboardType.Decimal),
                    singleLine = true,
                    isError = parsed == null,
                    supportingText = {
                        Text("${parameter.format(limits.first)} to " +
                            "${parameter.format(limits.last)}, step ${parameter.format(step)}")
                    },
                )
                if (limits.first < 0) {
                    GhostButton(onClick = {
                        val unsigned = input.text.trimStart('-', '−')
                        val text = if (unsigned.length < input.text.length) unsigned else "−$unsigned"
                        input = TextFieldValue(text, TextRange(text.length))
                    }) { Text(appString(R.string.change_sign)) }
                }
            }
            LaunchedEffect(focus) { focus.requestFocus() }
        },
        confirmButton = {
            PrimaryButton(enabled = parsed != null, onClick = { parsed?.let(apply) }) { Text(appString(R.string.apply)) }
        },
        dismissButton = { SecondaryButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}
