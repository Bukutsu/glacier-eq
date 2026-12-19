package com.bukutsu.glaciereq.dev

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.KeyboardArrowRight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private fun openUrl(context: Context, url: String) {
    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
}

private fun setUsbAttachAlias(context: Context, enabled: Boolean) {
    val component = ComponentName(context, "com.bukutsu.glaciereq.dev.UsbAttachAlias")
    context.packageManager.setComponentEnabledSetting(
        component,
        if (enabled) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
        PackageManager.DONT_KILL_APP,
    )
}

@Composable
internal fun SettingsScreen(usb: UsbModel, onOpenDeviceTab: () -> Unit) {
    val settings = AppStores.settingsOrNull()
    var section by rememberSaveable { mutableStateOf("root") }
    BackHandler(enabled = section != "root") { section = "root" }

    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        when (section) {
            "general" -> GeneralSection(settings, usb.current?.dac) { section = "root" }
            "appearance" -> AppearanceSection(settings) { section = "root" }
            "diagnostics" -> DiagnosticsSection(usb) { section = "root" }
            "about" -> AboutSection(onOpenDeviceTab) { section = "root" }
            else -> {
                Text("Saved automatically on this device.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 8.dp))

                val session = usb.current
                Row(
                    Modifier.fillMaxWidth().clickable { onOpenDeviceTab() }
                        .semantics { contentDescription = "Open device" }
                        .padding(vertical = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(session?.dac?.name ?: "No DAC connected",
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold)
                        Text(
                            when {
                                session == null -> "Connect a DAC to manage its sound controls and reset options."
                                session.dac.simulated -> "Simulated device"
                                else -> "Connected · tap to open Device"
                            },
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Icon(Icons.Filled.KeyboardArrowRight, contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                HorizontalDivider()

                SettingsLink("Behavior & audio", "Connection behavior and EQ editing") { section = "general" }
                SettingsLink("Interface & theme", "Theme, graph, and display preferences") { section = "appearance" }
                SettingsLink("Diagnostics & permissions", "Event logs and troubleshooting") { section = "diagnostics" }
                SettingsLink("About", "App version, project, and licenses") { section = "about" }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun SettingsLink(title: String, description: String, onClick: () -> Unit) {
    Column {
        Row(
            Modifier.fillMaxWidth().clickable(onClick = onClick)
                .semantics { contentDescription = title }
                .padding(vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold)
                Text(description, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Icon(Icons.Filled.KeyboardArrowRight, contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        HorizontalDivider()
    }
}

@Composable
private fun SectionHeader(title: String, onBack: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = onBack,
            modifier = Modifier.semantics { contentDescription = "Back" }) {
            Icon(Icons.Filled.ArrowBack, contentDescription = null)
        }
        Text(title, style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
    }
}

@Composable
private fun GeneralSection(settings: SettingsStore?, dac: Dac?, onBack: () -> Unit) {
    val context = LocalContext.current
    if (settings == null) {
        Text("Settings unavailable.")
        return
    }
    SectionHeader("Behavior & audio", onBack)
    SettingSwitchRow(
        title = "Read EQ on connection",
        description = "Read EQ automatically when a DAC connects.",
        checked = settings.autoRead,
        onChange = { settings.updateAutoRead(it) },
    )
    SettingSwitchRow(
        title = "Open when a DAC is plugged in",
        description = "Android offers to open Glacier EQ when you plug in a supported DAC, and the app gets access without asking again. Tick Always in Android's prompt to skip it next time.",
        checked = settings.openOnAttach,
        onChange = { enabled ->
            runCatching { setUsbAttachAlias(context, enabled) }
                .onSuccess {
                    settings.updateOpenOnAttach(enabled)
                }
                .onFailure {
                    AppStores.log("error", "settings", "Open on attach failed: ${it.message}")
                }
        },
    )
    SettingSwitchRow(
        title = "Verify EQ after writing",
        description = "Read back the EQ settings to check they were applied correctly. Required safety checks always run.",
        checked = settings.verifyWrites,
        onChange = { settings.updateVerifyWrites(it) },
    )
    val liveAvailable = dac?.supportsRamApply == true
    SettingSwitchRow(
        title = "Live apply",
        description = if (liveAvailable) {
            "Hear EQ edits on the DAC as you make them (sent to RAM). Save to DAC stores them in flash."
        } else {
            "Hear EQ edits on the DAC as you make them. Needs a connected DAC that supports it."
        },
        checked = settings.liveApply,
        enabled = liveAvailable,
        onChange = { settings.updateLiveApply(it) },
    )
    SettingSwitchRow(
        title = "Snap frequency to ISO steps",
        description = "Snap frequency sliders and values to standard 1/3-octave ISO steps.",
        checked = settings.snapIso,
        onChange = { settings.updateSnapIso(it) },
    )
    SettingSwitchRow(
        title = "Show frequency response graph",
        description = "Show the frequency response graph above the band controls.",
        checked = settings.showGraph,
        onChange = { settings.updateShowGraph(it) },
    )
    SettingSwitchRow(
        title = "Floating graph preview",
        description = "Keep the response graph in view while you scroll through bands on the EQ tab.",
        checked = settings.floatingPreview,
        onChange = { settings.updateFloatingPreview(it) },
    )
    SectionTitle("Keyboard shortcuts")
    listOf(
        "Ctrl/⌘ Z" to "Undo",
        "Ctrl/⌘ Shift Z or Ctrl/⌘ Y" to "Redo",
        "Ctrl/⌘ S" to "Save profile",
        "Ctrl/⌘ R" to "Read EQ from DAC",
        "Ctrl/⌘ Shift R" to "Reset EQ",
        "Ctrl/⌘ Enter" to "Write EQ to DAC",
    ).forEach { (keys, label) -> InfoRow(label, keys) }
}

@Composable
private fun AppearanceSection(settings: SettingsStore?, onBack: () -> Unit) {
    if (settings == null) {
        Text("Settings unavailable.")
        return
    }
    SectionHeader("Interface & theme", onBack)
    Text("Color theme", style = MaterialTheme.typography.titleMedium)
    Text("Select the app color scheme. Material You uses your wallpaper colors on Android 12 and newer.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    Column(Modifier.padding(vertical = 4.dp)) {
        themeOptions.forEach { option ->
            Row(
                Modifier.fillMaxWidth()
                    .clickable { settings.updateTheme(option.id) }
                    .semantics { contentDescription = option.label },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RadioButton(selected = settings.theme == option.id, onClick = { settings.updateTheme(option.id) })
                Column(Modifier.weight(1f)) {
                    Text(option.label)
                    Text(option.description, style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
    Text("Graph view mode", style = MaterialTheme.typography.titleMedium)
    Text("Shape normalizes curves at 1 kHz. Level shows absolute dB output.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    ChipRow(listOf("Shape", "Level"), if (settings.graphMode == "level") 1 else 0) { index ->
        settings.updateGraphMode(if (index == 1) "level" else "shape")
    }
}

@Composable
private fun DiagnosticsSection(usb: UsbModel, onBack: () -> Unit) {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    var query by rememberSaveable { mutableStateOf("") }
    var level by rememberSaveable { mutableStateOf("All") }
    val timeFormat = remember { SimpleDateFormat("HH:mm:ss", Locale.US) }
    val manager = remember { context.getSystemService(android.hardware.usb.UsbManager::class.java) }

    SectionHeader("Diagnostics & permissions", onBack)
    Text("USB host mode", style = MaterialTheme.typography.titleMedium)
    Text(
        if (manager != null) "Available on this device. Glacier asks Android for permission before opening a DAC."
        else "Not available on this device, so Glacier cannot reach a USB DAC.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    SectionTitle("Diagnostics log")
    Text("View USB traffic, connection events, and driver logs.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    OutlinedTextField(
        value = query,
        onValueChange = { query = it },
        label = { Text("Search log") },
        singleLine = true,
        modifier = Modifier.fillMaxWidth(),
    )
    ChipRow(listOf("All", "Error", "Warn", "Info"), listOf("All", "Error", "Warn", "Info").indexOf(level)) { index ->
        level = listOf("All", "Error", "Warn", "Info")[index]
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = {
            clipboard.setText(AnnotatedString(AppStores.logs.report(usb.current?.dac?.name)))
        }) { Text("Copy report") }
        OutlinedButton(onClick = {
            shareText(context, AppStores.logs.report(usb.current?.dac?.name), "Glacier EQ diagnostics")
        }) { Text("Share report") }
        TextButton(onClick = { AppStores.logs.clear() }) { Text("Clear log") }
    }
    val entries = AppStores.logs.entries.filter { entry ->
        (level == "All" || entry.level.equals(level, ignoreCase = true)) &&
            (query.isBlank() || entry.message.contains(query, ignoreCase = true) ||
                entry.source.contains(query, ignoreCase = true))
    }
    if (entries.isEmpty()) {
        Text("No log entries match.", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    Text("${entries.size} entries", style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    entries.takeLast(200).reversed().forEach { entry ->
        Column(Modifier.padding(vertical = 8.dp)) {
            Text(
                "${timeFormat.format(Date(entry.time))} · ${entry.level.uppercase()} · ${entry.source}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(entry.message, style = MaterialTheme.typography.bodySmall)
        }
        HorizontalDivider()
    }
}

@Composable
private fun AboutSection(onOpenDeviceTab: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    SectionHeader("About", onBack)
    Text("About Glacier EQ", style = MaterialTheme.typography.titleLarge)
    Text("Parametric equalizer and hardware DSP controller for USB DACs.",
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    InfoRow("Version", "0.1-dev (native Android preview)")
    InfoRow("Platform", "Android (USB HID)")
    InfoRow("Hardware target", "Supported USB DACs with HID EQ")
    InfoRow("License", "GPL-3.0-only")
    SectionTitle("Project links")
    LinkRow("Source code", "GitHub repository and releases") { openUrl(context, "https://github.com/Bukutsu/glacier-eq") }
    LinkRow("Supported devices", "Hardware compatibility and DAC profiles") { onOpenDeviceTab() }
    LinkRow("Troubleshooting", "Permissions, connection help, and guides") {
        openUrl(context, "https://github.com/Bukutsu/glacier-eq/wiki/Troubleshooting")
    }
    LinkRow("Report an issue", "Bug reports and feature requests") {
        openUrl(context, "https://github.com/Bukutsu/glacier-eq/issues")
    }
    SectionTitle("Software updates")
    Text("Android updates come as a new APK. Install the latest release from GitHub.",
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    Button(onClick = { openUrl(context, "https://github.com/Bukutsu/glacier-eq/releases") },
        modifier = Modifier.heightIn(min = 48.dp)) { Text("Get latest APK") }
    SectionTitle("How it works")
    Text("Glacier EQ communicates directly with supported USB DACs over HID. Parametric EQ settings are saved into device flash memory with no background battery drain.",
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    Text("This native preview talks to hardware through glacier-core. It installs alongside the previous Glacier EQ app and does not replace it yet.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun LinkRow(title: String, description: String, onClick: () -> Unit) {
    Column {
        Row(
            Modifier.fillMaxWidth().clickable(onClick = onClick)
                .semantics { contentDescription = title }
                .padding(vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold)
                Text(description, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Icon(Icons.Filled.KeyboardArrowRight, contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        HorizontalDivider()
    }
}
