package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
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
) {
    val snap: (Int) -> Int = { if (snapFrequency) snapToIso(it) else it }
    var tab by rememberSaveable { mutableIntStateOfCompat(0) }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        ChipRow(listOf("Frequency", "Gain", "Q factor"), tab) { tab = it }
        when (tab) {
            0 -> Control(Parameter.Frequency, band.hz, dac?.frequency ?: Parameter.Frequency.range, logScale = true) {
                onChange(band.copy(hz = snap(it)))
            }
            1 -> Control(Parameter.Gain, band.tenthsDb, dac?.gain ?: Parameter.Gain.range) {
                onChange(band.copy(tenthsDb = it))
            }
            else -> Control(Parameter.Quality, band.hundredthsQ, dac?.quality ?: Parameter.Quality.range, logScale = true) {
                onChange(band.copy(hundredthsQ = it))
            }
        }
    }
}

@Composable
private fun Control(
    parameter: Parameter, ticks: Int, limits: IntRange, logScale: Boolean = false, onChange: (Int) -> Unit,
) {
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
    Column(Modifier.padding(vertical = 4.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(
                Modifier.weight(1f).heightIn(min = 48.dp)
                    .clickable(role = Role.Button, onClickLabel = "Enter exact value") { editing = true },
            ) {
                Text(parameter.label, style = MaterialTheme.typography.labelLarge)
                Text(value, style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.primary)
            }
            for (step in listOf(-1, 1)) {
                val action = if (step < 0) "Decrease" else "Increase"
                IconButton(
                    onClick = { onChange(ticks + step) },
                    enabled = ticks + step in limits,
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp).semantics {
                        contentDescription = "$action ${parameter.label} by ${parameter.format(1)} ${parameter.unit}"
                        stateDescription = value
                    },
                ) {
                    Text(if (step < 0) "−" else "+", Modifier.clearAndSetSemantics {},
                        style = MaterialTheme.typography.headlineSmall)
                }
            }
        }
        Slider(
            value = sliderValue,
            onValueChange = { sliderValue = it },
            onValueChangeFinished = { onChange(fromFraction(sliderValue)) },
            valueRange = 0f..1f,
            modifier = Modifier.fillMaxWidth().semantics {
                contentDescription = "${parameter.label} slider"
                stateDescription = value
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
        title = { Text("Edit ${parameter.label.lowercase()}") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                OutlinedTextField(
                    value = input,
                    onValueChange = { input = it },
                    modifier = Modifier.focusRequester(focus),
                    label = { Text(parameter.label) },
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
                    }) { Text("Change sign") }
                }
            }
            LaunchedEffect(focus) { focus.requestFocus() }
        },
        confirmButton = {
            TextButton(enabled = parsed != null, onClick = { parsed?.let(apply) }) { Text("Apply") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
