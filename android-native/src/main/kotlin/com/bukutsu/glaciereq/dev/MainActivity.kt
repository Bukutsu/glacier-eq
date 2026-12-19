package com.bukutsu.glaciereq.dev

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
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
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

class MainActivity : ComponentActivity() {
    private val usb by viewModels<UsbModel>()
    private val editor by viewModels<EditorModel>()

    override fun onResume() {
        super.onResume()
        usb.scan()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppStores.init(this)
        enableEdgeToEdge()
        setContent {
            val settings = AppStores.settingsOrNull()
            MaterialTheme(colorScheme = glacierScheme(settings?.theme ?: "system")) {
                GlacierShell(usb, editor)
            }
        }
    }
}

private data class Destination(
    val id: String,
    val label: String,
    val filled: ImageVector,
    val outlined: ImageVector,
)

// Three top-level destinations. Settings lives behind the header gear.
private val destinations = listOf(
    Destination("eq", "EQ", Icons.Filled.Tune, Icons.Outlined.Tune),
    Destination("library", "Library", Icons.Filled.Folder, Icons.Outlined.Folder),
    Destination("device", "Device", Icons.Filled.Usb, Icons.Outlined.Usb),
)

@Composable
private fun GlacierShell(usb: UsbModel, editor: EditorModel) {
    var tab by rememberSaveable { mutableStateOf("eq") }
    var lastMainTab by rememberSaveable { mutableStateOf("eq") }
    var librarySection by rememberSaveable { mutableStateOf("Profiles") }
    var resetCounter by rememberSaveable { mutableIntStateOfCompat(0) }
    var eqMenu by remember { mutableStateOf(false) }
    var resetEqConfirm by remember { mutableStateOf(false) }
    var saveConfirm by remember { mutableStateOf(false) }
    var profileDialog by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val clipboard = LocalClipboardManager.current
    val exportFile = rememberExportLauncher()
    val session = usb.current
    val settings = AppStores.settingsOrNull()
    val config = LocalConfiguration.current
    val wideWindow = config.screenWidthDp >= 700 && config.screenHeightDp >= 500

    fun selectMain(id: String) {
        if (tab == id) {
            resetCounter++
        } else {
            tab = id
            lastMainTab = id
        }
    }

    BackHandler(enabled = tab != "eq") {
        tab = if (tab == "settings") lastMainTab else "eq"
    }

    LaunchedEffect(editor.message) {
        if (editor.message.isNotEmpty()) {
            snackbar.showSnackbar(editor.message)
            editor.updateMessage("")
        }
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
    fun SaveAction() {
        if (session != null) {
            val saveEnabled = unsaved && !session.writing
            ExtendedFloatingActionButton(
                onClick = { if (saveEnabled) saveConfirm = true },
                icon = {
                    if (session.writing) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                    } else {
                        Icon(Icons.Filled.Save, contentDescription = null)
                    }
                },
                text = { Text(if (session.writing) "Saving…" else "Save to DAC") },
                containerColor = if (saveEnabled) MaterialTheme.colorScheme.primaryContainer
                    else MaterialTheme.colorScheme.surfaceContainer,
                contentColor = if (saveEnabled) MaterialTheme.colorScheme.onPrimaryContainer
                    else MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier
                    .then(if (saveEnabled) Modifier else Modifier.semantics { disabled() })
                    .semantics { contentDescription = "Save to DAC" },
            )
        } else {
            ExtendedFloatingActionButton(
                onClick = { profileDialog = true },
                icon = { Icon(Icons.Filled.Save, contentDescription = null) },
                text = { Text("Save profile") },
                modifier = Modifier.semantics { contentDescription = "Save profile" },
            )
        }
    }

    @Composable
    fun Header() {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val dotColor = when {
                session == null -> MaterialTheme.colorScheme.outline
                session.dac.simulated -> MaterialTheme.colorScheme.tertiary
                else -> MaterialTheme.colorScheme.primary
            }
            Box(Modifier.size(8.dp).clip(CircleShape).background(dotColor))
            Spacer(Modifier.width(10.dp))
            Column(
                Modifier.weight(1f).clickable(onClickLabel = "Open device", indication = null, interactionSource = remember { MutableInteractionSource() }) { selectMain("device") },
            ) {
                Text(
                    session?.dac?.name ?: "No DAC connected",
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                )
                Text(
                    statusLine,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                )
            }
            if (tab == "eq") {
                IconButton(onClick = { editor.undo() }, enabled = editor.canUndo,
                    modifier = Modifier.semantics { contentDescription = "Undo" }) {
                    Icon(Icons.Filled.Undo, contentDescription = null)
                }
                IconButton(onClick = { editor.redo() }, enabled = editor.canRedo,
                    modifier = Modifier.semantics { contentDescription = "Redo" }) {
                    Icon(Icons.Filled.Redo, contentDescription = null)
                }
                Box {
                    IconButton(onClick = { eqMenu = true },
                        modifier = Modifier.semantics { contentDescription = "EQ actions" }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = null)
                    }
                    DropdownMenu(expanded = eqMenu, onDismissRequest = { eqMenu = false }) {
                        if (session != null) {
                            DropdownMenuItem(
                                text = { Text("Read EQ from DAC") },
                                enabled = !session.writing,
                                onClick = { eqMenu = false; usb.reread(session) },
                            )
                        }
                        DropdownMenuItem(
                            text = { Text("Copy EQ text") },
                            onClick = {
                                eqMenu = false
                                clipboard.setText(AnnotatedString(editor.toJson()))
                                editor.updateMessage("EQ text copied to the clipboard.")
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Save EQ file") },
                            onClick = { eqMenu = false; exportFile(editor.toJson()) },
                        )
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text("Reset EQ…") },
                            onClick = { eqMenu = false; resetEqConfirm = true },
                        )
                    }
                }
            }
            IconButton(
                onClick = { tab = "settings" },
                modifier = Modifier.semantics { contentDescription = "Settings" },
            ) {
                Icon(
                    Icons.Outlined.Settings,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }

    val navBottomPad = if (wideWindow) 0.dp
        else 88.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    @Composable
    fun TabContent(bottomInset: androidx.compose.ui.unit.Dp) {
        AnimatedContent(
            targetState = tab,
            transitionSpec = {
                (fadeIn(tween(210, delayMillis = 90)) +
                    scaleIn(initialScale = 0.92f, animationSpec = tween(210, delayMillis = 90))) togetherWith
                    fadeOut(tween(90))
            },
            label = "destination",
        ) { destination ->
            key(resetCounter) {
                when (destination) {
                    "library" -> LibraryScreen(
                        usb = usb,
                        editor = editor,
                        section = librarySection,
                        onSectionChange = { librarySection = it },
                        onOpenEq = { tab = "eq" },
                        bottomInset = bottomInset,
                    )
                    "device" -> DeviceScreen(usb, bottomInset = bottomInset)
                    else -> EqScreen(
                        usb = usb,
                        editor = editor,
                        bottomInset = bottomInset,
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
            )
        } else if (wideWindow) {
            Row(Modifier.fillMaxSize()) {
                NavigationRail(
                    header = {
                        if (tab == "eq" && fabVisible) {
                            FloatingActionButton(
                                onClick = {
                                    if (session != null) {
                                        if (unsaved && !session.writing) saveConfirm = true
                                    } else {
                                        profileDialog = true
                                    }
                                },
                                modifier = Modifier.semantics {
                                    contentDescription = if (session != null) "Save to DAC" else "Save profile"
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
                            icon = {
                                Icon(
                                    if (selected) destination.filled else destination.outlined,
                                    contentDescription = null,
                                )
                            },
                            label = { Text(destination.label) },
                        )
                    }
                }
                Column(Modifier.weight(1f).statusBarsPadding()) {
                    Header()
                    Box(Modifier.weight(1f)) { TabContent(0.dp) }
                    SnackbarHost(snackbar)
                }
            }
        } else {
            Box(Modifier.fillMaxSize()) {
                Column(Modifier.fillMaxSize().statusBarsPadding()) {
                    Header()
                    Box(Modifier.weight(1f)) { TabContent(navBottomPad + 16.dp) }
                }
                SnackbarHost(
                    snackbar,
                    Modifier.align(Alignment.BottomCenter)
                        .padding(bottom = navBottomPad + 8.dp),
                )
                Row(
                    Modifier.align(Alignment.BottomCenter).navigationBarsPadding()
                        .padding(horizontal = 20.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    FloatingNavBar(
                        activeId = tab,
                        onSelect = { selectMain(it) },
                    )
                    AnimatedVisibility(
                        visible = fabVisible,
                        enter = fadeIn(tween(180)) + scaleIn(tween(180)),
                        exit = fadeOut(tween(120)) + scaleOut(tween(120)),
                    ) {
                        SaveAction()
                    }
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
                    usb.save(session, reading, editor.bands, editor.preampTenths, slot)
                    editor.markSaved(editor.profileName)
                }
            },
        )
    }
    if (resetEqConfirm) {
        val dac = session?.dac
        val flatBands = dac?.let { List(it.numBands) { i -> Band(isoFrequencies.getOrElse(i * 3) { 1000 }, 0, 100) } }
            ?: editor.bands.map { it.copy(tenthsDb = 0, enabled = true) }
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
    if (profileDialog) {
        ProfileNameDialog(
            title = "Save EQ as profile",
            initial = editor.profileName ?: "",
            help = "Profiles are stored on this device. Saving with the name of the profile in the editor updates it.",
            onDismiss = { profileDialog = false },
            onConfirm = { name ->
                profileDialog = false
                val saved = AppStores.profiles().save(name, editor.toJson())
                editor.markSaved(saved.name)
                editor.updateMessage("Saved profile ${saved.name}.")
            },
        )
    }
}

@Composable
private fun FloatingNavBar(
    activeId: String,
    onSelect: (String) -> Unit,
) {
    Surface(
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shadowElevation = 6.dp,
        tonalElevation = 2.dp,
    ) {
        Row(
            Modifier.padding(8.dp).animateContentSize().selectableGroup(),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            destinations.forEach { destination ->
                val selected = activeId == destination.id
                Surface(
                    onClick = { onSelect(destination.id) },
                    shape = CircleShape,
                    color = if (selected) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent,
                    modifier = Modifier.semantics {
                        contentDescription = destination.label
                        this.selected = selected
                        role = Role.Tab
                    },
                ) {
                    Row(
                        Modifier.heightIn(min = 48.dp)
                            .padding(horizontal = if (selected) 18.dp else 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(
                            if (selected) destination.filled else destination.outlined,
                            contentDescription = null,
                            tint = if (selected) MaterialTheme.colorScheme.onSecondaryContainer
                                else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (selected) {
                            Spacer(Modifier.width(8.dp))
                            Text(
                                destination.label,
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.onSecondaryContainer,
                            )
                        }
                    }
                }
            }
        }
    }
}
