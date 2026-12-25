package com.bukutsu.glaciereq.dev

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

class MainActivity : ComponentActivity() {
    override fun attachBaseContext(base: android.content.Context) {
        val language = base.getSharedPreferences("glacier", MODE_PRIVATE)
            .getString("language", "system")
        super.attachBaseContext(if (language.isNullOrEmpty() || language == "system") base else {
            val locale = java.util.Locale.forLanguageTag(language)
            val config = android.content.res.Configuration(base.resources.configuration)
            config.setLocale(locale)
            config.setLocales(android.os.LocaleList(locale))
            base.createConfigurationContext(config)
        })
    }

    private val usb by viewModels<UsbModel>()
    private val editor by viewModels<EditorModel>()

    override fun onResume() {
        super.onResume()
        usb.scan()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppStores.init(this)
        // Demo builds simulate the full UI: connect the simulated DAC so EQ,
        // Device controls, Tuning captures and Settings all render their
        // connected states without hardware. Release builds skip this.
        if (savedInstanceState == null && BuildConfig.DEBUG) usb.connectSimulated()
        enableEdgeToEdge()
        setContent {
            val settings = AppStores.settingsOrNull()
            val theme = settings?.theme ?: DEFAULT_THEME
            val customTheme = settings?.customTheme
            val glacier = glacierTheme(theme, customTheme)
            val scheme = glacier.scheme
            val context = LocalContext.current
            val typography = remember(context) { glacierTypography(context.assets) }
            val isDark = scheme.background.luminance() < 0.5f
            LaunchedEffect(isDark, scheme.background) {
                val barStyle = if (isDark) {
                    SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
                } else {
                    SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
                }
                enableEdgeToEdge(statusBarStyle = barStyle, navigationBarStyle = barStyle)
                window.decorView.setBackgroundColor(scheme.background.toArgb())
            }
            LaunchedEffect(theme, scheme.primary) {
                AppStores.logs.add("INFO", "theme", themeDiagnostics(context, theme, scheme))
            }
            MaterialTheme(
                colorScheme = scheme,
                typography = typography,
                shapes = glacierShapes,
            ) {
                CompositionLocalProvider(LocalGlacierColors provides glacier.colors) {
                    GlacierShell(usb, editor)
                }
            }
        }
    }
}

private class Destination(val id: String, @androidx.annotation.StringRes val label: Int, val icon: String)

// The desktop's pages, in its order. The sidebar leaves a gap before Device.
private val destinations = listOf(
    Destination("eq", R.string.nav_eq, "sliders-horizontal"),
    Destination("tuning", R.string.nav_tuning, "target"),
    Destination("profiles", R.string.nav_profiles, "folder"),
    Destination("device", R.string.nav_device, "cpu"),
    Destination("settings", R.string.settings, "settings"),
)

/** Wide windows get the sidebar and a side panel; everything else stacks. */
internal fun isWideWindow(config: android.content.res.Configuration): Boolean =
    config.screenWidthDp >= 840

/** Whether the DAC holds the EQ in the editor, with a color for it. */
@Composable
private fun connectionStatus(session: Connection?, unsaved: Boolean): Pair<Color, String> {
    val good = LocalGlacierColors.current.band(3)
    val attention = MaterialTheme.colorScheme.secondary
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    return when {
        session == null -> quiet to appString(R.string.status_offline)
        session.writing -> attention to appString(R.string.status_working)
        session.dac.simulated -> attention to appString(R.string.simulation)
        session.reading == null -> quiet to appString(R.string.status_unknown)
        unsaved -> attention to appString(R.string.status_not_saved)
        else -> good to appString(R.string.status_saved)
    }
}

@Composable
private fun GlacierShell(usb: UsbModel, editor: EditorModel) {
    var tab by rememberSaveable { mutableStateOf("eq") }
    // A full-screen page over the tabs: "catalog", "log" or none.
    var page by rememberSaveable { mutableStateOf<String?>(null) }
    var tuningStartSearch by rememberSaveable { mutableStateOf(false) }
    val context = LocalContext.current
    var resetCounter by rememberSaveable { mutableIntStateOfCompat(0) }
    var resetEqConfirm by remember { mutableStateOf(false) }
    var saveConfirm by remember { mutableStateOf(false) }
    var profileDialog by remember { mutableStateOf(false) }
    var pendingProfileSave by remember { mutableStateOf<String?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val stateHolder = rememberSaveableStateHolder()
    val session = usb.current
    val settings = AppStores.settingsOrNull()
    val wide = isWideWindow(LocalConfiguration.current)

    fun selectTab(id: String) {
        if (tab == id) resetCounter++ else tab = id
    }

    fun write(session: Connection, slot: Int) {
        val reading = session.reading ?: return
        val written = EditorSnapshot(editor.bands, editor.preampTenths)
        usb.save(session, reading, written.bands, written.preampTenths, slot) { verified ->
            editor.markWritten(session.dac, written, verified)
        }
    }

    BackHandler(enabled = tab != "eq") { tab = "eq" }

    LaunchedEffect(editor.message) {
        if (editor.message.isNotEmpty()) {
            val text = editor.message
            editor.updateMessage("")
            snackbar.showSnackbar(text)
        }
    }

    LaunchedEffect(usb.connectionNotice) {
        val event = usb.connectionNotice ?: return@LaunchedEffect
        usb.consumeConnectionNotice(event.seq)
        // Let error notices take priority over transient connection info.
        if (!event.isError && usb.notice.isNotEmpty()) return@LaunchedEffect
        val text = if (event.connected) {
            if (event.name.isNotEmpty()) resString(context, R.string.dac_connected_name, event.name)
            else resString(context, R.string.dac_connected_notice)
        } else {
            if (event.name.isNotEmpty()) resString(context, R.string.dac_disconnected_name, event.name)
            else resString(context, R.string.dac_disconnected_notice)
        }
        snackbar.showSnackbar(
            message = text,
            duration = SnackbarDuration.Short,
        )
    }

    val unsaved = session?.reading?.let { !session.dac.holds(it, editor.bands, editor.preampTenths) } ?: false
    val (statusColor, statusText) = connectionStatus(session, unsaved)

    @Composable
    fun Header() {
        Row(
            Modifier.fillMaxWidth().height(HEADER_HEIGHT).padding(start = if (wide) 20.dp else 16.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val name = when (tab) {
                "eq" -> editor.profileName ?: appString(R.string.nav_eq)
                else -> appString(destinations.first { it.id == tab }.label)
            }
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    name, Modifier.weight(1f, fill = false).semantics { heading() },
                    style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                // The sidebar says this in words.
                if (tab == "eq" && !wide) {
                    Spacer(Modifier.width(10.dp))
                    Box(
                        Modifier.size(7.dp).background(statusColor, CircleShape)
                            .semantics { contentDescription = statusText },
                    )
                }
            }
            if (tab == "eq") {
                AppIconButton("undo-2", appString(R.string.undo), editor::undo, enabled = editor.canUndo)
                AppIconButton("redo-2", appString(R.string.redo), editor::redo, enabled = editor.canRedo)
                EqMenu(
                    usb, editor, onSaveProfile = { profileDialog = true }, onReset = { resetEqConfirm = true },
                )
                if (session == null) {
                    Spacer(Modifier.width(4.dp))
                    PrimaryButton(onClick = { usb.scan(); tab = "device" }) {
                        IconLabel("link", appString(R.string.connect))
                    }
                } else {
                    AppIconButton(
                        "save", appString(R.string.write_to_dac), { saveConfirm = true },
                        enabled = unsaved && !session.writing, primary = true,
                    )
                }
            }
        }
    }

    @Composable
    fun Page() {
        AnimatedContent(
            targetState = tab,
            transitionSpec = { fadeIn(tween(120)) togetherWith fadeOut(tween(60)) },
            label = "page",
        ) { shown ->
            stateHolder.SaveableStateProvider(shown) {
                when (shown) {
                    "tuning" -> TuningScreen(
                        usb = usb,
                        editor = editor,
                        onUseInEditor = { tab = "eq" },
                        startInSearch = tuningStartSearch,
                        onConsumeStartSearch = { tuningStartSearch = false },
                    )
                    "profiles" -> ProfilesScreen(
                        usb = usb, editor = editor, onOpenEq = { tab = "eq" }, resetCounter = resetCounter,
                    )
                    "device" -> DeviceScreen(usb, resetCounter = resetCounter, onOpenCatalog = { page = "catalog" })
                    "settings" -> SettingsScreen(
                        usb = usb, onMessage = editor::updateMessage,
                        onOpenCatalog = { page = "catalog" }, onOpenLog = { page = "log" },
                    )
                    else -> EqScreen(
                        usb = usb,
                        editor = editor,
                        resetCounter = resetCounter,
                        onOpenTuningSearch = {
                            tuningStartSearch = true
                            tab = "tuning"
                        },
                        onAutoSave = { if (session != null && !session.compareHeld) write(session, -1) },
                    )
                }
            }
        }
    }

    Surface(Modifier.fillMaxSize()) {
        Box {
            when (page) {
                "catalog" -> CatalogScreen(onBack = { page = null })
                "log" -> DiagnosticsLogScreen(usb, onBack = { page = null })
                else -> if (wide) {
                    Row(Modifier.fillMaxSize()) {
                        Sidebar(tab, ::selectTab, session, statusColor, statusText)
                        Column(
                            Modifier.weight(1f).windowInsetsPadding(
                                WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical + WindowInsetsSides.End),
                            ),
                        ) {
                            Header()
                            Box(Modifier.weight(1f)) { Page() }
                        }
                    }
                } else {
                    Column(Modifier.fillMaxSize()) {
                        Column(
                            Modifier.weight(1f).windowInsetsPadding(
                                WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal),
                            ),
                        ) {
                            Header()
                            Box(Modifier.weight(1f)) { Page() }
                        }
                        BottomTabs(tab, ::selectTab)
                    }
                }
            }
            SnackbarHost(
                snackbar,
                Modifier.align(if (wide) Alignment.BottomEnd else Alignment.BottomCenter).safeDrawingPadding()
                    .padding(bottom = if (wide || page != null) 0.dp else BOTTOM_TABS_HEIGHT).widthIn(max = 420.dp),
            ) { data ->
                Snackbar(
                    snackbarData = data,
                    shape = MaterialTheme.shapes.medium,
                    containerColor = LocalGlacierColors.current.popover,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                )
            }
        }
    }

    if (saveConfirm && session != null) {
        SaveToDacDialog(
            dac = session.dac,
            verify = settings?.verifyWrites != false,
            onDismiss = { saveConfirm = false },
            onConfirm = { slot ->
                saveConfirm = false
                write(session, slot)
            },
        )
    }
    if (resetEqConfirm) {
        val dac = session?.dac
        val flatBands = flatBands(dac?.numBands ?: editor.bands.size)
        ConfirmDialog(
            title = "Reset EQ to flat?",
            body = "Every band goes to 0 dB and the preamp to 0 dB. Undo can bring the current EQ back.",
            confirmLabel = "Reset EQ",
            onDismiss = { resetEqConfirm = false },
            onConfirm = {
                resetEqConfirm = false
                editor.resetAll(flatBands)
                editor.updateMessage("EQ reset to flat in the editor.")
            },
        )
    }
    pendingProfileSave?.let { name ->
        ConfirmDialog(
            title = "Replace profile " + name + "?",
            body = "A profile with this name is already stored on this device. Saving replaces it.",
            confirmLabel = "Replace",
            onDismiss = { pendingProfileSave = null },
            onConfirm = {
                pendingProfileSave = null
                val saved = AppStores.profiles().save(name, editor.toJson())
                editor.markSaved(saved.name)
                editor.updateMessage("Saved profile " + saved.name + ".")
            },
        )
    }
    if (profileDialog) {
        ProfileNameDialog(
            title = "Save EQ as profile",
            initial = editor.profileName ?: "",
            help = "Profiles are stored on this device. Saving with the name of the profile in the editor updates it.",
            onDismiss = { profileDialog = false },
            onConfirm = { name ->
                profileDialog = false
                if (name.equals("Flat", ignoreCase = true)) {
                    editor.updateMessage("Flat is the built-in flat profile; choose another name.")
                } else if (AppStores.profiles().exists(name)) {
                    pendingProfileSave = name
                } else {
                    val saved = AppStores.profiles().save(name, editor.toJson())
                    editor.markSaved(saved.name)
                    editor.updateMessage("Saved profile ${saved.name}.")
                }
            },
        )
    }
}

/** What can be done with the EQ in the editor, besides editing it. */
@Composable
private fun EqMenu(usb: UsbModel, editor: EditorModel, onSaveProfile: () -> Unit, onReset: () -> Unit) {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val exportFile = rememberExportLauncher()
    var open by remember { mutableStateOf(false) }
    val session = usb.current

    @Composable
    fun Item(icon: String, label: Int, enabled: Boolean = true, action: () -> Unit) {
        DropdownMenuItem(
            text = { Text(appString(label)) }, leadingIcon = { AppIcon(icon) }, enabled = enabled,
            onClick = { open = false; action() },
        )
    }

    Box {
        AppIconButton("dots-three-vertical", appString(R.string.sem_eq_actions), { open = true })
        AppMenu(expanded = open, onDismissRequest = { open = false }) {
            if (session != null) {
                Item("download", R.string.read_eq_from_dac, enabled = !session.writing) { usb.reread(session) }
            }
            Item("folder", R.string.save_profile, action = onSaveProfile)
            Item("copy", R.string.copy_eq_text) {
                clipboard.setText(AnnotatedString(editor.autoEqText()))
                editor.updateMessage("EQ text copied to the clipboard.")
            }
            Item("arrow-down-to-line", R.string.save_eq_file) { exportFile(editor.autoEqText()) }
            Item("share", R.string.share_eq_text) { shareText(context, editor.autoEqText(), "Glacier EQ") }
            Item("rotate-cw", R.string.reset_eq, action = onReset)
        }
    }
}

private val BOTTOM_TABS_HEIGHT = 60.dp

@Composable
private fun BottomTabs(tab: String, onSelect: (String) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().background(LocalGlacierColors.current.sidebar)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
            .height(BOTTOM_TABS_HEIGHT).padding(horizontal = 8.dp, vertical = 5.dp).selectableGroup(),
    ) {
        destinations.forEach { destination ->
            val active = tab == destination.id
            val color = if (active) colors.onSurface else colors.onSurfaceVariant
            Column(
                Modifier.weight(1f).fillMaxHeight().clip(MaterialTheme.shapes.small)
                    .background(if (active) LocalGlacierColors.current.selected else Color.Transparent)
                    .selectable(active, role = Role.Tab) { onSelect(destination.id) },
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
            ) {
                AppIcon(destination.icon, size = 20.dp, tint = color)
                Text(
                    appString(destination.label), style = MaterialTheme.typography.labelSmall, color = color,
                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun Sidebar(
    tab: String, onSelect: (String) -> Unit, session: Connection?, statusColor: Color, statusText: String,
) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier.background(LocalGlacierColors.current.sidebar)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical + WindowInsetsSides.Start))
            .width(208.dp).fillMaxHeight().padding(10.dp),
    ) {
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).selectableGroup(),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            destinations.forEach { destination ->
                if (destination.id == "device") Spacer(Modifier.height(12.dp))
                val active = tab == destination.id
                val color = if (active) colors.onSurface else colors.onSurfaceVariant
                Row(
                    Modifier.fillMaxWidth().height(CONTROL_HEIGHT).clip(MaterialTheme.shapes.small)
                        .background(if (active) LocalGlacierColors.current.selected else Color.Transparent)
                        .selectable(active, role = Role.Tab) { onSelect(destination.id) }
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    AppIcon(destination.icon, tint = color)
                    Text(appString(destination.label), style = MaterialTheme.typography.labelLarge, color = color)
                }
            }
        }
        Row(
            Modifier.fillMaxWidth().clip(MaterialTheme.shapes.small).clickable { onSelect("device") }.padding(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column {
                Text(
                    session?.dac?.name ?: appString(R.string.no_dac_connected),
                    style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    color = if (session == null) colors.onSurfaceVariant else colors.onSurface,
                )
                if (session != null) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(6.dp).background(statusColor, CircleShape))
                        Spacer(Modifier.width(6.dp))
                        Text(
                            statusText, style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant,
                            maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

/** Reports which palette Android actually published, for on-device triage. */
private fun themeDiagnostics(context: android.content.Context, theme: String, scheme: ColorScheme): String {
    fun hex(color: Color) = "#%08X".format(color.toArgb())
    val parts = mutableListOf(
        "theme=" + theme,
        "dark=" + (scheme.background.luminance() < 0.5f),
        "primary=" + hex(scheme.primary),
        "primaryContainer=" + hex(scheme.primaryContainer),
        "secondary=" + hex(scheme.secondary),
        "tertiary=" + hex(scheme.tertiary),
    )
    if (android.os.Build.VERSION.SDK_INT >= 31) {
        parts += "accent1_100=#%08X".format(context.getColor(android.R.color.system_accent1_100))
        parts += "accent1_500=#%08X".format(context.getColor(android.R.color.system_accent1_500))
        parts += "accent1_800=#%08X".format(context.getColor(android.R.color.system_accent1_800))
        parts += "neutral2_500=#%08X".format(context.getColor(android.R.color.system_neutral2_500))
        parts += "accent1_200=#%08X".format(context.getColor(android.R.color.system_accent1_200))
        parts += "neutral1_900=#%08X".format(context.getColor(android.R.color.system_neutral1_900))
    }
    return parts.joinToString(" ").also { android.util.Log.i("GlacierTheme", it) }
}
