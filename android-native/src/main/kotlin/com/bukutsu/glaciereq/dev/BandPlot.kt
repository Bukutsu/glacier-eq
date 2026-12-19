package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.log10

@Composable
internal fun BandPlot(bands: List<Band>, selected: Int, extent: Int) {
    val colors = MaterialTheme.colorScheme
    val band = bands[selected]
    val gain = Parameter.Gain.format(band.tenthsDb)
    Surface(shape = MaterialTheme.shapes.large, color = colors.surfaceContainer) {
        Column(Modifier.padding(16.dp).clearAndSetSemantics {
            contentDescription = "Band gains by frequency. Band ${selected + 1}: ${band.hz} Hz, $gain dB"
        }) {
            Text("Band ${selected + 1}", style = MaterialTheme.typography.labelLarge)
            Text("${band.hz} Hz   $gain dB", color = colors.primary,
                style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
            Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.height(168.dp), verticalArrangement = Arrangement.SpaceBetween,
                    horizontalAlignment = Alignment.End) {
                    for (tick in listOf("+$extent", "0", "−$extent")) {
                        Text(tick, style = MaterialTheme.typography.labelMedium)
                    }
                }
                Canvas(Modifier.weight(1f).height(144.dp).padding(horizontal = 14.dp)) {
                    val grid = colors.onSurface.copy(alpha = 0.16f)
                    for (i in 0..4) {
                        val y = size.height * i / 4
                        drawLine(if (i == 2) colors.onSurfaceVariant else grid,
                            Offset(0f, y), Offset(size.width, y), 1.dp.toPx())
                    }
                    // Three decades, 20 Hz to 20 kHz. Stems show settings, not a DSP response.
                    for (i in 0..3) {
                        val x = size.width * i / 3
                        drawLine(grid, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx())
                    }
                    for (index in bands.indices.sortedBy { it == selected }) {
                        val point = bands[index]
                        val x = size.width * log10(point.hz / 20f) / 3
                        val tip = Offset(x, center.y * (1 - point.tenthsDb / (10f * extent)))
                        val active = index == selected
                        val color = if (!point.enabled) colors.outline else if (active) colors.primary else colors.onSurfaceVariant
                        drawLine(color, Offset(x, center.y), tip, if (active) 5.dp.toPx() else 2.dp.toPx())
                        drawCircle(color, if (active) 7.dp.toPx() else 4.dp.toPx(), tip,
                            style = if (point.enabled) androidx.compose.ui.graphics.drawscope.Fill else Stroke(2.dp.toPx()))
                        if (active) drawCircle(color, 11.dp.toPx(), tip, style = Stroke(2.dp.toPx()))
                    }
                }
            }
            Row(Modifier.fillMaxWidth().padding(start = 24.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("20 Hz", style = MaterialTheme.typography.labelMedium)
                if (androidx.compose.ui.platform.LocalDensity.current.fontScale <= 1.3f) {
                    Text("200", style = MaterialTheme.typography.labelMedium)
                    Text("2k", style = MaterialTheme.typography.labelMedium)
                }
                Text("20 kHz", style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}

@Composable
internal fun BandPicker(bands: List<Band>, selected: Int, onSelect: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        bands.forEachIndexed { index, band ->
            val active = index == selected
            val colors = MaterialTheme.colorScheme
            Surface(
                shape = if (active) MaterialTheme.shapes.extraLarge else MaterialTheme.shapes.large,
                color = if (active) colors.primary else colors.surfaceContainer,
            ) {
                Box(
                    Modifier.width(76.dp).height(56.dp)
                        .selectable(active, role = Role.RadioButton) { onSelect(index) }
                        .semantics {
                            contentDescription = "Band ${index + 1}, ${band.hz} Hz, " +
                                "${Parameter.Gain.format(band.tenthsDb)} dB"
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Column(
                        Modifier.clearAndSetSemantics {},
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            "${index + 1}",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            color = if (active) colors.onPrimary else colors.onSurface,
                        )
                        Text(
                            if (band.hz >= 1000) "${band.hz / 1000.0}k Hz".replace(".0k", "k") else "${band.hz} Hz",
                            style = MaterialTheme.typography.labelSmall,
                            color = if (active) colors.onPrimary else colors.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
}

