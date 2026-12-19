package com.bukutsu.glaciereq.dev

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Headphones
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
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
    Destination("device", "Device", Icons.Filled.Headphones, Icons.Outlined.Headphones),
)

@Composable
private fun GlacierShell(usb: UsbModel, editor: EditorModel) {
    var tab by rememberSaveable { mutableStateOf("eq") }
    var lastMainTab by rememberSaveable { mutableStateOf("eq") }
    var librarySection by rememberSaveable { mutableStateOf("Profiles") }
    var resetCounter by rememberSaveable { mutableIntStateOfCompat(0) }
    val snackbar = remember { SnackbarHostState() }
    val session = usb.current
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

    val statusLine = when {
        session == null -> "Offline"
        session.dac.simulated -> "Simulation · no hardware changes"
        session.writing -> "Working…"
        session.reading != null &&
            (editor.bands != session.reading!!.bands ||
                editor.preampTenths != session.reading!!.preampTenths) -> "DAC: changes not written"
        session.reading != null -> "DAC: matches editor"
        else -> "Connected"
    }

    @Composable
    fun Header() {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
            Column(Modifier.weight(1f)) {
                Text(
                    session?.dac?.name ?: editor.profileName ?: "Offline editing",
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
            if (session == null) {
                TextButton(onClick = { selectMain("device") }) { Text("Connect") }
            } else if (!session.writing) {
                TextButton(onClick = { usb.reread(session) }) { Text("Read EQ") }
            }
            IconButton(
                onClick = { tab = "settings" },
                modifier = Modifier.semantics { contentDescription = "Settings" },
            ) {
                Icon(Icons.Filled.Settings, contentDescription = null)
            }
        }
    }

    @Composable
    fun TabContent() {
        AnimatedContent(
            targetState = tab,
            transitionSpec = {
                val order = listOf("eq", "library", "device", "settings")
                val fromIndex = order.indexOf(initialState)
                val toIndex = order.indexOf(targetState)
                val direction = if (toIndex >= fromIndex) 1 else -1
                (fadeIn(tween(200)) +
                    slideInHorizontally(tween(220)) { direction * it / 4 }) togetherWith
                    (fadeOut(tween(160)) +
                        slideOutHorizontally(tween(200)) { -direction * it / 4 })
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
                    )
                    "device" -> DeviceScreen(usb)
                    "settings" -> SettingsScreen(usb, onOpenDeviceTab = { tab = "device"; lastMainTab = "device" })
                    else -> EqScreen(
                        usb = usb,
                        editor = editor,
                        onOpenProfiles = {
                            librarySection = "Profiles"
                            selectMain("library")
                        },
                    )
                }
            }
        }
    }

    Surface(Modifier.fillMaxSize()) {
        if (wideWindow) {
            Row(Modifier.fillMaxSize()) {
                NavigationRail {
                    destinations.forEach { destination ->
                        val selected = (if (tab == "settings") lastMainTab else tab) == destination.id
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
                            modifier = Modifier.semantics { contentDescription = destination.label },
                        )
                    }
                }
                Column(Modifier.weight(1f).statusBarsPadding()) {
                    Header()
                    Box(Modifier.weight(1f)) { TabContent() }
                    SnackbarHost(snackbar)
                }
            }
        } else {
            Box(Modifier.fillMaxSize()) {
                Column(Modifier.fillMaxSize().statusBarsPadding()) {
                    Header()
                    Box(Modifier.weight(1f).padding(bottom = 112.dp)) { TabContent() }
                }
                SnackbarHost(
                    snackbar,
                    Modifier.align(Alignment.BottomCenter).padding(bottom = 120.dp),
                )
                FloatingNavBar(
                    activeId = if (tab == "settings") lastMainTab else tab,
                    onSelect = { selectMain(it) },
                    modifier = Modifier.align(Alignment.BottomCenter),
                )
            }
        }
    }
}

@Composable
private fun FloatingNavBar(
    activeId: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shadowElevation = 6.dp,
        tonalElevation = 2.dp,
        modifier = modifier.navigationBarsPadding().padding(horizontal = 20.dp, vertical = 12.dp),
    ) {
        Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            destinations.forEach { destination ->
                val selected = activeId == destination.id
                Surface(
                    onClick = { onSelect(destination.id) },
                    shape = CircleShape,
                    color = if (selected) MaterialTheme.colorScheme.primaryContainer else Color.Transparent,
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
                            tint = if (selected) MaterialTheme.colorScheme.onPrimaryContainer
                                else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (selected) {
                            Spacer(Modifier.width(8.dp))
                            Text(
                                destination.label,
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                        }
                    }
                }
            }
        }
    }
}
