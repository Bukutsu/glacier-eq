package com.bukutsu.glaciereq.dev

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.LinkOff
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Redo
import androidx.compose.material.icons.filled.Save
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.Undo
import androidx.compose.material.icons.filled.Usb
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material.icons.outlined.Usb
import androidx.compose.material3.*
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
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
            val theme = settings?.theme ?: "system"
            val customTheme = settings?.customTheme
            val scheme = glacierScheme(theme, customTheme)
            val context = LocalContext.current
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
                typography = glacierTypography,
                shapes = glacierShapes,
            ) {
                CompositionLocalProvider(LocalCurvePalette provides curvePalette(theme, scheme)) {
                    GlacierShell(usb, editor)
                }
            }
        }
    }
}

private data class Destination(
    val id: String,
    @androidx.annotation.StringRes val labelRes: Int,
    val filled: ImageVector,
    val outlined: ImageVector,
)

// Three top-level destinations. Settings lives behind the header gear.
private val destinations = listOf(
    Destination("eq", R.string.nav_equalizer, Icons.Filled.Tune, Icons.Outlined.Tune),
    Destination("library", R.string.nav_library, Icons.Filled.Folder, Icons.Outlined.Folder),
    Destination("device", R.string.nav_device, Icons.Filled.Usb, Icons.Outlined.Usb),
)

/** Wide windows get the rail and two-pane editor; everything else stacks. */
internal fun isWideWindow(config: android.content.res.Configuration): Boolean =
    config.screenWidthDp >= 700



@Composable
private fun GlacierShell(usb: UsbModel, editor: EditorModel) {
    var tab by rememberSaveable { mutableStateOf("eq") }
    var lastMainTab by rememberSaveable { mutableStateOf("eq") }
    var tuningFrom by rememberSaveable { mutableStateOf("library") }
    var tuningStartSearch by rememberSaveable { mutableStateOf(false) }
    var catalogFrom by rememberSaveable { mutableStateOf("device") }
    var importRequest by rememberSaveable { mutableIntStateOfCompat(0) }
    var pasteRequest by rememberSaveable { mutableIntStateOfCompat(0) }
    var libraryMenu by remember { mutableStateOf(false) }
    val context = LocalContext.current
    var resetCounter by rememberSaveable { mutableIntStateOfCompat(0) }
    var eqMenu by remember { mutableStateOf(false) }
    var resetEqConfirm by remember { mutableStateOf(false) }
    var saveConfirm by remember { mutableStateOf(false) }
    var profileDialog by remember { mutableStateOf(false) }
    var pendingProfileSave by remember { mutableStateOf<String?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val stateHolder = rememberSaveableStateHolder()
    val clipboard = LocalClipboardManager.current
    val exportFile = rememberExportLauncher()
    val session = usb.current
    val settings = AppStores.settingsOrNull()
    val config = LocalConfiguration.current
    val wideWindow = isWideWindow(config)

    fun selectMain(id: String) {
        if (tab == id) {
            resetCounter++
        } else {
            tab = id
            lastMainTab = id
        }
    }

    BackHandler(enabled = tab != "eq") {
        when (tab) {
            "settings" -> tab = lastMainTab
            "tuning" -> tab = tuningFrom
            "catalog" -> tab = catalogFrom
            else -> selectMain("eq")
        }
    }

    LaunchedEffect(editor.message, tab) {
        if (editor.message.isNotEmpty() && (tab == "eq" || tab == "library" || tab == "device")) {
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

    val liveSuffix = if (settings?.liveApply == true && session?.dac?.supportsRamApply == true) " · Live" else ""
    val statusLine = when {
        session == null -> "Editing offline"
        session.dac.simulated -> "Simulated"
        session.writing -> "Working"
        session.reading != null &&
            (editor.bands != session.reading!!.bands ||
                editor.preampTenths != session.reading!!.preampTenths) -> "Changes not written"
        session.reading != null -> "Matches DAC"
        else -> "Connected"
    } + liveSuffix

    val unsaved = session?.reading?.let { reading ->
        editor.bands != reading.bands || editor.preampTenths != reading.preampTenths
    } ?: false
    val fabVisible = tab == "eq" && (session == null || unsaved || session.writing == true)

    @Composable
    fun Header() {
        Row(
            Modifier.fillMaxWidth().statusBarsPadding().heightIn(min = 64.dp)
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val dotColor = when {
                session == null -> MaterialTheme.colorScheme.outline
                session.dac.simulated -> MaterialTheme.colorScheme.tertiary
                else -> MaterialTheme.colorScheme.primary
            }
            val statusIcon = if (session == null) Icons.Filled.LinkOff else Icons.Filled.Link
            Icon(
                statusIcon,
                contentDescription = null,
                tint = dotColor,
                modifier = Modifier.size(18.dp),
            )
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    when (tab) {
                        "library" -> appString(R.string.nav_library)
                        "device" -> session?.dac?.name ?: appString(R.string.nav_device)
                        else -> editor.profileName ?: appString(R.string.nav_equalizer)
                    },
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                )
                Text(
                    if (tab == "device" && session == null) "Not connected" else statusLine,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                )
            }
            if (tab == "eq") {
                if (session == null) {
                    if (!wideWindow) TextButton(onClick = { profileDialog = true }) { Text(appString(R.string.save_profile)) }
                } else if (!wideWindow && unsaved && !session.writing) {
                    // With live apply on, edits are already playing from RAM;
                    // the header action persists them to flash instead.
                    val liveOn = settings?.liveApply == true && session.dac.supportsRamApply
                    TextButton(onClick = { saveConfirm = true }) {
                        Text(appString(if (liveOn) R.string.save_to_dac else R.string.write_to_dac))
                    }
                } else if (!wideWindow && session.writing) {
                    TextButton(onClick = {}, enabled = false) { Text(appString(R.string.saving)) }
                }
                if (editor.canUndo) IconButton(onClick = { editor.undo() },
                    modifier = Modifier.semantics { contentDescription = resString(context, R.string.undo) }) {
                    Icon(Icons.Filled.Undo, contentDescription = null)
                }
                Box {
                    IconButton(onClick = { eqMenu = true },
                        modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_eq_actions) }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = null)
                    }
                    DropdownMenu(expanded = eqMenu, onDismissRequest = { eqMenu = false }) {
                        DropdownMenuItem(
                            text = { Text(appString(R.string.undo)) },
                            enabled = editor.canUndo,
                            onClick = { eqMenu = false; editor.undo() },
                        )
                        DropdownMenuItem(
                            text = { Text(appString(R.string.redo)) },
                            enabled = editor.canRedo,
                            onClick = { eqMenu = false; editor.redo() },
                        )
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text(appString(R.string.tune_headphones)) },
                            onClick = { eqMenu = false; tuningFrom = "eq"; tab = "tuning" },
                        )
                        if (session != null) {
                            DropdownMenuItem(
                                text = { Text(appString(R.string.read_eq_from_dac)) },
                                enabled = !session.writing,
                                onClick = { eqMenu = false; usb.reread(session) },
                            )
                        }
                        DropdownMenuItem(
                            text = { Text(appString(R.string.copy_eq_text)) },
                            onClick = {
                                eqMenu = false
                                clipboard.setText(AnnotatedString(editor.autoEqText()))
                                editor.updateMessage("EQ text copied to the clipboard.")
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(appString(R.string.save_eq_file)) },
                            onClick = { eqMenu = false; exportFile(editor.autoEqText()) },
                        )
                        DropdownMenuItem(
                            text = { Text(appString(R.string.share_eq_text)) },
                            onClick = { eqMenu = false; shareText(context, editor.autoEqText(), "Glacier EQ") },
                        )
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text(appString(R.string.reset_eq)) },
                            onClick = { eqMenu = false; resetEqConfirm = true },
                        )
                    }
                }
            }
            if (tab == "library") {
                Box {
                    IconButton(onClick = { libraryMenu = true },
                        modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_library_actions) }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = null)
                    }
                    DropdownMenu(expanded = libraryMenu, onDismissRequest = { libraryMenu = false }) {
                        DropdownMenuItem(
                            text = { Text(appString(R.string.import_file)) },
                            onClick = { libraryMenu = false; importRequest++ },
                        )
                        DropdownMenuItem(
                            text = { Text(appString(R.string.paste_eq_text)) },
                            onClick = { libraryMenu = false; pasteRequest++ },
                        )
                    }
                }
            }
            IconButton(
                onClick = { tab = "settings" },
                modifier = Modifier.semantics { contentDescription = resString(context, R.string.settings) },
            ) {
                Icon(
                    Icons.Outlined.Settings,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }

    @Composable
    fun TabContent(bottomInset: Dp) {
        AnimatedContent(
            targetState = tab,
            transitionSpec = {
                (fadeIn(tween(210, delayMillis = 90)) +
                    scaleIn(initialScale = 0.92f, animationSpec = tween(210, delayMillis = 90))) togetherWith
                    fadeOut(tween(90))
            },
            label = "destination",
        ) { destination ->
            stateHolder.SaveableStateProvider(destination) {
                when (destination) {
                    "library" -> LibraryScreen(
                        usb = usb,
                        editor = editor,
                        onOpenEq = { selectMain("eq") },
                        onOpenTuning = { tuningFrom = "library"; tab = "tuning" },
                        bottomInset = bottomInset,
                        resetCounter = resetCounter,
                        importRequest = importRequest,
                        pasteRequest = pasteRequest,
                    )
                    "device" -> DeviceScreen(
                        usb, bottomInset = bottomInset, resetCounter = resetCounter,
                        onOpenCatalog = { catalogFrom = "device"; tab = "catalog" },
                    )
                    else -> EqScreen(
                        usb = usb,
                        editor = editor,
                        bottomInset = bottomInset,
                        resetCounter = resetCounter,
                        onOpenTuningSearch = {
                            tuningFrom = "eq"
                            tuningStartSearch = true
                            tab = "tuning"
                        },
                        onAutoSave = {
                            val s = session
                            val reading = s?.reading
                            if (s != null && reading != null && !s.writing && !s.compareHeld) {
                                usb.save(s, reading, editor.bands, editor.preampTenths, -1) { success ->
                                    if (success) editor.markSaved(editor.profileName)
                                }
                            }
                        },
                    )
                }
            }
        }
    }

    Surface(Modifier.fillMaxSize()) {
        if (tab == "settings") {
            SettingsScreen(
                usb = usb,
                onOpenDeviceTab = { selectMain("device") },
                onClose = { tab = lastMainTab },
                onOpenCatalog = { catalogFrom = "settings"; tab = "catalog" },
            )
        } else if (tab == "catalog") {
            CatalogScreen(onBack = { tab = catalogFrom })
        } else if (tab == "tuning") {
            stateHolder.SaveableStateProvider("tuning") {
                TuningScreen(
                    usb = usb,
                    editor = editor,
                    onBack = { tab = tuningFrom },
                    onUseInEditor = { selectMain("eq") },
                    startInSearch = tuningStartSearch,
                    onConsumeStartSearch = { tuningStartSearch = false },
                )
            }
        } else if (wideWindow) {
            Row(Modifier.fillMaxSize()) {
                NavigationRail(
                    header = {
                        AnimatedVisibility(
                            visible = fabVisible,
                            enter = fadeIn(tween(180)) + scaleIn(tween(180)),
                            exit = fadeOut(tween(120)) + scaleOut(tween(120)),
                        ) {
                            FloatingActionButton(
                                onClick = {
                                    if (session != null) {
                                        if (unsaved && !session.writing) saveConfirm = true
                                    } else {
                                        profileDialog = true
                                    }
                                },
                                modifier = Modifier.semantics {
                                    contentDescription = if (session != null) resString(context, R.string.write_to_dac) else resString(context, R.string.save_profile)
                                },
                            ) {
                                Icon(Icons.Filled.Save, contentDescription = null)
                            }
                        }
                    },
                ) {
                    destinations.forEach { destination ->
                        val selected = tab == destination.id
                        NavigationRailItem(
                            selected = selected,
                            onClick = { selectMain(destination.id) },
                            colors = NavigationRailItemDefaults.colors(
                                selectedIconColor = MaterialTheme.colorScheme.onSurface,
                                selectedTextColor = MaterialTheme.colorScheme.onSurface,
                                unselectedIconColor = MaterialTheme.colorScheme.onSurfaceVariant,
                                unselectedTextColor = MaterialTheme.colorScheme.onSurfaceVariant,
                                indicatorColor = MaterialTheme.colorScheme.secondaryContainer,
                            ),
                            icon = {
                                Icon(
                                    if (selected) destination.filled else destination.outlined,
                                    contentDescription = null,
                                )
                            },
                            label = { Text(appString(destination.labelRes)) },
                        )
                    }
                }
                Box(Modifier.weight(1f)) {
                    Column(
                        Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding(),
                    ) {
                        Header()
                        Box(Modifier.weight(1f)) { TabContent(0.dp) }
                    }
                    SnackbarHost(
                        snackbar,
                        Modifier.align(Alignment.BottomCenter).navigationBarsPadding(),
                    ) { data ->
                        Snackbar(
                            snackbarData = data,
                            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        )
                    }
                }
            }
        } else {
            Scaffold(
                topBar = { Header() },
                bottomBar = {
                    NavigationBar {
                        destinations.forEach { destination ->
                            NavigationBarItem(
                                selected = tab == destination.id,
                                onClick = { selectMain(destination.id) },
                                colors = NavigationBarItemDefaults.colors(
                                    selectedIconColor = MaterialTheme.colorScheme.onSurface,
                                    selectedTextColor = MaterialTheme.colorScheme.onSurface,
                                    unselectedIconColor = MaterialTheme.colorScheme.onSurfaceVariant,
                                    unselectedTextColor = MaterialTheme.colorScheme.onSurfaceVariant,
                                    indicatorColor = MaterialTheme.colorScheme.secondaryContainer,
                                ),
                                icon = {
                                    Icon(
                                        if (tab == destination.id) destination.filled else destination.outlined,
                                        contentDescription = null,
                                    )
                                },
                                label = { Text(appString(destination.labelRes)) },
                            )
                        }
                    }
                },
                snackbarHost = {
                    SnackbarHost(snackbar) { data ->
                        Snackbar(
                            snackbarData = data,
                            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        )
                    }
                },
            ) { padding ->
                Box(Modifier.fillMaxSize().padding(padding)) {
                    TabContent(16.dp)
                }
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
                val reading = session.reading
                if (reading != null) {
                    usb.save(session, reading, editor.bands, editor.preampTenths, slot) { success ->
                        if (success) editor.markSaved(editor.profileName)
                    }
                }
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
