package com.bukutsu.glaciereq.dev

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private const val REPOSITORY = "https://github.com/Bukutsu/glacier-eq"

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
internal fun SettingsScreen(
    usb: UsbModel, onMessage: (String) -> Unit, onOpenCatalog: () -> Unit, onOpenLog: () -> Unit,
) {
    val settings = AppStores.settingsOrNull() ?: return
    var section by rememberSaveable { mutableIntStateOf(0) }
    ReadingColumn(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        PageTabs(
            listOf(R.string.tab_general, R.string.tab_appearance, R.string.tab_diagnostics, R.string.tab_about)
                .map { appString(it) },
            section, { section = it },
        )
        when (section) {
            0 -> GeneralSettings(settings, liveAvailable = usb.current?.dac?.supportsRamApply == true)
            1 -> AppearanceSettings(settings)
            2 -> DiagnosticsSettings(onOpenLog)
            else -> AboutSettings(onMessage, onOpenCatalog)
        }
    }
}

@Composable
private fun GeneralSettings(settings: SettingsStore, liveAvailable: Boolean) {
    val context = LocalContext.current
    AppCard {
        val language = languageOptions.indexOfFirst { it.tag == settings.language }
        SettingRow(appString(R.string.language)) {
            SelectField(
                appString(R.string.language), languageOptions.map { it.label }, language,
                onSelect = {
                    settings.updateLanguage(languageOptions[it].tag)
                    (context as? android.app.Activity)?.recreate()
                },
                Modifier.width(184.dp),
            )
        }
    }
    AppCard {
        SettingSwitchRow(appString(R.string.setting_auto_read), settings.autoRead, settings::updateAutoRead)
        SettingSwitchRow(
            appString(R.string.setting_open_on_attach), settings.openOnAttach,
            onChange = { enabled ->
                runCatching { setUsbAttachAlias(context, enabled) }
                    .onSuccess { settings.updateOpenOnAttach(enabled) }
                    .onFailure { AppStores.log("error", "settings", "Open on attach failed: ${it.message}") }
            },
        )
        SettingSwitchRow(
            appString(R.string.setting_verify), settings.verifyWrites, settings::updateVerifyWrites,
            help = appString(R.string.setting_verify_help),
        )
        SettingSwitchRow(
            appString(R.string.live_apply), settings.liveApply, settings::updateLiveApply,
            help = appString(R.string.live_apply_help), enabled = liveAvailable,
            note = if (liveAvailable) null else appString(R.string.live_apply_needs_ram),
        )
        SettingSwitchRow(
            appString(R.string.auto_save), settings.autoSave, settings::updateAutoSave,
            help = appString(R.string.auto_save_help), enabled = liveAvailable && settings.liveApply,
        )
    }
    AppCard {
        SettingSwitchRow(appString(R.string.setting_show_graph), settings.showGraph, settings::updateShowGraph)
        SettingSwitchRow(
            appString(R.string.setting_snap), settings.snapIso, settings::updateSnapIso,
            help = appString(R.string.setting_snap_help),
        )
    }
}

@Composable
private fun AppearanceSettings(settings: SettingsStore) {
    val scheme = MaterialTheme.colorScheme
    AppCard {
        SettingRow(appString(R.string.theme)) {
            SelectField(
                appString(R.string.theme), themeOptions.map { appString(it.labelRes) },
                themeOptions.indexOfFirst { it.id == settings.theme },
                onSelect = {
                    val selected = themeOptions[it].id
                    if (selected == "custom" && settings.customTheme == null) {
                        settings.updateCustomTheme(captureCustomThemeFromScheme(scheme))
                    }
                    settings.updateTheme(selected)
                },
                Modifier.width(184.dp),
            )
        }
        ChoiceRow(
            appString(R.string.graph_mode), listOf(appString(R.string.graph_shape), appString(R.string.graph_level)),
            if (settings.graphMode == "level") 1 else 0, help = appString(R.string.graph_mode_help),
        ) { settings.updateGraphMode(if (it == 1) "level" else "shape") }
    }
    if (settings.theme == "custom") {
        val custom = settings.customTheme ?: remember(scheme) { captureCustomThemeFromScheme(scheme) }
        CustomThemeEditor(value = custom, onChange = { settings.updateCustomTheme(it) })
    }
}

@Composable
private fun DiagnosticsSettings(onOpenLog: () -> Unit) {
    val context = LocalContext.current
    val usbHost = remember { context.packageManager.hasSystemFeature(PackageManager.FEATURE_USB_HOST) }
    AppCard {
        SettingRow(appString(R.string.usb_host_mode)) {
            Text(
                if (usbHost) "Available" else "Not available on this device",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        SettingRow(appString(R.string.diagnostics_log)) {
            SecondaryButton(onClick = onOpenLog) { IconLabel("terminal", appString(R.string.view_logs)) }
        }
    }
}

@Composable
private fun AboutSettings(onMessage: (String) -> Unit, onOpenCatalog: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var checking by remember { mutableStateOf(false) }
    AppCard {
        SettingRow(appString(R.string.version), note = "${BuildConfig.VERSION_NAME}, GPL-3.0-only") {
            SecondaryButton(
                enabled = !checking,
                onClick = {
                    checking = true
                    scope.launch {
                        val result = runCatching { UpdateChecker.check() }
                        checking = false
                        result.onSuccess { update ->
                            if (update == null) onMessage("Glacier EQ is up to date.")
                            else openUrl(context, update.releaseUrl)
                        }.onFailure { onMessage("Could not check for updates: ${it.message}") }
                    }
                },
            ) { Text(if (checking) "Checking…" else appString(R.string.check_for_updates)) }
        }
        LinkRow(appString(R.string.get_latest_apk), external = true) { openUrl(context, "$REPOSITORY/releases") }
    }
    AppCard {
        LinkRow(appString(R.string.supported_devices), onClick = onOpenCatalog)
        LinkRow(appString(R.string.troubleshooting), external = true) { openUrl(context, "$REPOSITORY/wiki/Troubleshooting") }
        LinkRow(appString(R.string.report_an_issue), external = true) { openUrl(context, "$REPOSITORY/issues") }
        LinkRow(appString(R.string.source_code), external = true) { openUrl(context, REPOSITORY) }
    }
}

@Composable
internal fun DiagnosticsLogScreen(usb: UsbModel, onBack: () -> Unit) {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    var query by rememberSaveable { mutableStateOf("") }
    var level by rememberSaveable { mutableIntStateOf(0) }
    val timeFormat = remember { SimpleDateFormat("HH:mm:ss", Locale.US) }
    val levels = listOf("All", "Error", "Warn", "Info")
    val entries = AppStores.logs.entries.filter { entry ->
        (level == 0 || entry.level.equals(levels[level], ignoreCase = true)) &&
            (query.isBlank() || entry.message.contains(query, ignoreCase = true) ||
                entry.source.contains(query, ignoreCase = true))
    }
    val shown = entries.takeLast(200).reversed()

    fun report(): String {
        val dac = usb.current?.dac
        return AppStores.logs.report(
            dac?.name, dac?.let { "%04X:%04X".format(it.vid, it.pid) }, dac?.family ?: dac?.controls,
            if (dac?.simulated == true) "Simulated" else "USB HID",
        )
    }

    SubPage(
        appString(R.string.diagnostics_log), onBack,
        actions = {
            AppIconButton("trash", appString(R.string.clear_log), { AppStores.logs.clear() })
            AppIconButton("copy", appString(R.string.copy_report), { clipboard.setText(AnnotatedString(report())) })
            AppIconButton("share", appString(R.string.sem_share_report), { shareText(context, report(), "Glacier EQ diagnostics") })
        },
    ) {
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SearchField(query, { query = it }, "Search log")
            Segmented(levels, level, { level = it })
        }
        if (shown.isEmpty()) {
            EmptyState("terminal", "No log entries match")
        } else {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                items(shown) { entry ->
                    Column {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            val tone = when (entry.level.lowercase()) {
                                "error" -> MaterialTheme.colorScheme.error
                                "warn" -> MaterialTheme.colorScheme.secondary
                                else -> MaterialTheme.colorScheme.onSurfaceVariant
                            }
                            Text(entry.source, style = MaterialTheme.typography.labelMedium, color = tone)
                            Text(
                                timeFormat.format(Date(entry.time)), style = MaterialTheme.typography.labelMedium.tabular,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Text(entry.message, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}
