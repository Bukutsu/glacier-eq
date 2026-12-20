package com.bukutsu.glaciereq.dev

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SettingsScreen(usb: UsbModel, onOpenDeviceTab: () -> Unit, onClose: () -> Unit, onOpenCatalog: () -> Unit = {}) {
    val settings = AppStores.settingsOrNull()
    val context = LocalContext.current
    var showLog by rememberSaveable { mutableStateOf(false) }
    BackHandler(enabled = showLog) { showLog = false }
    if (showLog) {
        DiagnosticsLogScreen(usb) { showLog = false }
        return
    }
    val dac = usb.current?.dac
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val snackbar = remember { SnackbarHostState() }
    val usbManager = remember {
        context.getSystemService(android.hardware.usb.UsbManager::class.java)
    }
    val transparent = ListItemDefaults.colors(containerColor = Color.Transparent)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Settings") },
                navigationIcon = {
                    IconButton(
                        onClick = onClose,
                        modifier = Modifier.semantics { contentDescription = "Back" },
                    ) {
                        Icon(Icons.Filled.ArrowBack, contentDescription = null)
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
                scrollBehavior = scrollBehavior,
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.TopCenter) {
            LazyColumn(
                Modifier.widthIn(max = 640.dp).fillMaxSize(),
                contentPadding = PaddingValues(bottom = 16.dp),
            ) {
                if (settings == null) {
                    item {
                        Text("Settings unavailable.", Modifier.padding(16.dp))
                    }
                } else {
                    item { SectionTitle("Connection") }
                    item {
                        SettingSwitchRow(
                            title = "Read EQ on connection",
                            description = "Read the DAC's EQ when it connects.",
                            checked = settings.autoRead,
                            onChange = { settings.updateAutoRead(it) },
                        )
                    }
                    item {
                        SettingSwitchRow(
                            title = "Open when a DAC is plugged in",
                            description = "Android offers to open Glacier EQ for supported DACs.",
                            checked = settings.openOnAttach,
                            onChange = { enabled ->
                                runCatching { setUsbAttachAlias(context, enabled) }
                                    .onSuccess { settings.updateOpenOnAttach(enabled) }
                                    .onFailure {
                                        AppStores.log("error", "settings", "Open on attach failed: ${it.message}")
                                    }
                            },
                        )
                    }
                    item {
                        SettingSwitchRow(
                            title = "Verify after writing",
                            description = "Read the EQ back to confirm the write.",
                            checked = settings.verifyWrites,
                            onChange = { settings.updateVerifyWrites(it) },
                        )
                    }
                    item {
                        val liveAvailable = dac?.supportsRamApply == true
                        SettingSwitchRow(
                            title = "Live apply",
                            description = if (liveAvailable) {
                                "Hear edits on the DAC as you make them."
                            } else {
                                "Needs a connected DAC that supports it."
                            },
                            checked = settings.liveApply,
                            enabled = liveAvailable,
                            onChange = { settings.updateLiveApply(it) },
                        )
                    }
                    item { SectionTitle("Equalizer") }
                    item {
                        SettingSwitchRow(
                            title = "Snap frequency to ISO steps",
                            description = "Snap sliders and typed values to 1/3-octave ISO steps.",
                            checked = settings.snapIso,
                            onChange = { settings.updateSnapIso(it) },
                        )
                    }
                    item {
                        SettingSwitchRow(
                            title = "Show response graph",
                            description = "Show the graph above the band controls.",
                            checked = settings.showGraph,
                            onChange = { settings.updateShowGraph(it) },
                        )
                    }
                    item {
                        Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                            Text("Graph mode", style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Spacer(Modifier.height(8.dp))
                            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                                listOf("Shape", "Level").forEachIndexed { index, label ->
                                    SegmentedButton(
                                        selected = (settings.graphMode == "level") == (index == 1),
                                        onClick = { settings.updateGraphMode(if (index == 1) "level" else "shape") },
                                        shape = SegmentedButtonDefaults.itemShape(index = index, count = 2),
                                    ) { Text(label) }
                                }
                            }
                            Text("Shape aligns curves at 1 kHz.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(top = 4.dp))
                        }
                    }
                    item { SectionTitle("Appearance") }
                    item {
                        var themeSheet by remember { mutableStateOf(false) }
                        val current = themeOptions.firstOrNull { it.id == settings.theme }
                        ListItem(
                            headlineContent = { Text("Theme") },
                            supportingContent = { Text(current?.label ?: settings.theme) },
                            colors = transparent,
                            modifier = Modifier.clickable(onClickLabel = "Theme") { themeSheet = true },
                        )
                        if (themeSheet) {
                            ChoiceSheet(
                                title = "Theme",
                                options = themeOptions.map { it.label },
                                selectedIndex = themeOptions.indexOfFirst { it.id == settings.theme },
                                onSelect = { settings.updateTheme(themeOptions[it].id) },
                                onDismiss = { themeSheet = false },
                                descriptions = themeOptions.map { it.description },
                            )
                        }
                    }
                    item { SectionTitle("Diagnostics") }
                    item {
                        ListItem(
                            headlineContent = { Text("USB host mode") },
                            supportingContent = {
                                Text(if (usbManager != null) "Available" else "Not available on this device")
                            },
                            colors = transparent,
                        )
                    }
                    item {
                        ListItem(
                            headlineContent = { Text("Diagnostics log") },
                            supportingContent = { Text("${AppStores.logs.entries.size} entries") },
                            colors = transparent,
                            modifier = Modifier.clickable(onClickLabel = "Diagnostics log") { showLog = true },
                        )
                    }
                    item { SectionTitle("About") }
                    item {
                        ListItem(
                            headlineContent = { Text("Version") },
                            supportingContent = { Text("0.1-dev · GPL-3.0-only") },
                            colors = transparent,
                        )
                    }
                    item {
                        ListItem(
                            headlineContent = { Text("Source code") },
                            colors = transparent,
                            modifier = Modifier.clickable { openUrl(context, "https://github.com/Bukutsu/glacier-eq") },
                        )
                    }
                    item {
                        ListItem(
                            headlineContent = { Text("Supported devices") },
                            colors = transparent,
                            modifier = Modifier.clickable { onOpenCatalog() },
                        )
                    }
                    item {
                        ListItem(
                            headlineContent = { Text("Troubleshooting") },
                            colors = transparent,
                            modifier = Modifier.clickable {
                                openUrl(context, "https://github.com/Bukutsu/glacier-eq/wiki/Troubleshooting")
                            },
                        )
                    }
                    item {
                        ListItem(
                            headlineContent = { Text("Report an issue") },
                            colors = transparent,
                            modifier = Modifier.clickable {
                                openUrl(context, "https://github.com/Bukutsu/glacier-eq/issues")
                            },
                        )
                    }
                    item {
                        var checking by remember { mutableStateOf(false) }
                        val scope = rememberCoroutineScope()
                        ListItem(
                            headlineContent = { Text("Check for updates") },
                            supportingContent = {
                                Text(if (checking) "Checking…" else "Version 0.1-dev")
                            },
                            colors = transparent,
                            modifier = Modifier.clickable(enabled = !checking) {
                                checking = true
                                scope.launch {
                                    val result = runCatching { UpdateChecker.check() }
                                    checking = false
                                    result.onSuccess { update ->
                                        if (update == null) {
                                            snackbar.showSnackbar("Glacier EQ is up to date.")
                                        } else {
                                            openUrl(context, update.releaseUrl)
                                        }
                                    }.onFailure {
                                        snackbar.showSnackbar("Could not check for updates: ${it.message}")
                                    }
                                }
                            },
                        )
                    }
                    item {
                        ListItem(
                            headlineContent = { Text("Get latest APK") },
                            supportingContent = { Text("Install the latest release from GitHub.") },
                            colors = transparent,
                            modifier = Modifier.clickable {
                                openUrl(context, "https://github.com/Bukutsu/glacier-eq/releases")
                            },
                        )
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DiagnosticsLogScreen(usb: UsbModel, onBack: () -> Unit) {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    var query by rememberSaveable { mutableStateOf("") }
    var level by rememberSaveable { mutableStateOf("All") }
    var menu by remember { mutableStateOf(false) }
    val timeFormat = remember { SimpleDateFormat("HH:mm:ss", Locale.US) }
    val levels = listOf("All", "Error", "Warn", "Info")
    val entries = AppStores.logs.entries.filter { entry ->
        (level == "All" || entry.level.equals(level, ignoreCase = true)) &&
            (query.isBlank() || entry.message.contains(query, ignoreCase = true) ||
                entry.source.contains(query, ignoreCase = true))
    }
    val shown = entries.takeLast(200).reversed()
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Diagnostics log") },
                navigationIcon = {
                    IconButton(onClick = onBack,
                        modifier = Modifier.semantics { contentDescription = "Back" }) {
                        Icon(Icons.Filled.ArrowBack, contentDescription = null)
                    }
                },
                actions = {
                    IconButton(
                        onClick = {
                            shareText(context, AppStores.logs.report(usb.current?.dac?.name), "Glacier EQ diagnostics")
                        },
                        modifier = Modifier.semantics { contentDescription = "Share report" },
                    ) {
                        Icon(Icons.Filled.Share, contentDescription = null)
                    }
                    Box {
                        IconButton(onClick = { menu = true },
                            modifier = Modifier.semantics { contentDescription = "Log actions" }) {
                            Icon(Icons.Filled.MoreVert, contentDescription = null)
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(
                                text = { Text("Copy report") },
                                onClick = {
                                    menu = false
                                    clipboard.setText(AnnotatedString(AppStores.logs.report(usb.current?.dac?.name)))
                                },
                            )
                            DropdownMenuItem(
                                text = { Text("Clear log") },
                                onClick = {
                                    menu = false
                                    AppStores.logs.clear()
                                    scope.launch { snackbar.showSnackbar("Log cleared") }
                                },
                            )
                        }
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.TopCenter) {
            Column(Modifier.widthIn(max = 640.dp).fillMaxSize()) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    FilterField(query, { query = it }, "Search log")
                    Spacer(Modifier.height(8.dp))
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                        levels.forEachIndexed { index, name ->
                            SegmentedButton(
                                selected = level == name,
                                onClick = { level = name },
                                shape = SegmentedButtonDefaults.itemShape(index = index, count = levels.size),
                            ) { Text(name) }
                        }
                    }
                    Text("${entries.size} entries", style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 6.dp))
                }
                if (shown.isEmpty()) {
                    EmptyState(
                        title = "No log entries match.",
                        body = "Try another search or level.",
                    )
                } else {
                    LazyColumn(Modifier.fillMaxSize()) {
                        items(shown) { entry ->
                            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                                Text(
                                    "${timeFormat.format(Date(entry.time))} · ${entry.level.uppercase()} · ${entry.source}",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                Text(entry.message, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                }
            }
        }
    }
}
