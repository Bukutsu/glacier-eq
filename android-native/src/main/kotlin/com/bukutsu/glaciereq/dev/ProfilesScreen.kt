package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

private fun profileSummary(profile: StoredProfile): String {
    val (bands, preamp) = try {
        bandsFromJson(JSONObject(profile.json))
    } catch (_: Exception) {
        return "Unreadable profile"
    }
    val active = bands.count { it.enabled }
    return "$active active bands · preamp ${Parameter.Gain.format(preamp)} dB · ${bands.size} total"
}

@Composable
internal fun ProfilesScreen(usb: UsbModel, editor: EditorModel, onOpenEq: () -> Unit, bottomInset: androidx.compose.ui.unit.Dp = 0.dp, resetCounter: Int = 0, onOpenTuning: () -> Unit = {}) {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    val store = remember { AppStores.profiles() }
    var profiles by remember { mutableStateOf(store.load()) }
    var query by rememberSaveable { mutableStateOf("") }
    var nameDialog by remember { mutableStateOf(false) }
    var renameTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var deleteTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var loadTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var pasteDialog by remember { mutableStateOf(false) }
    var saveToDacTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var menuFor by remember { mutableStateOf<String?>(null) }
    val exportFile = rememberExportLauncher()
    val session = usb.current

    fun reload() { profiles = store.load() }

    val importFile = rememberImportLauncher { text, _ ->
        scope.launch(Dispatchers.IO) {
            val parsed = runCatching { AppStores.core.parseAutoEqText(text) }
            withContext(Dispatchers.Main) {
                parsed.onSuccess { (reading, name, _) ->
                    val profileName = name?.takeIf { it.isNotBlank() } ?: "Imported EQ"
                    store.save(profileName, bandsToJson(reading.bands, reading.preampTenths).toString())
                    reload()
                    editor.updateMessage("Imported profile $profileName.")
                }.onFailure { editor.updateMessage("Could not import EQ: ${it.message}") }
            }
        }
    }

    val shown = profiles.filter {
        query.isBlank() || it.name.contains(query, ignoreCase = true)
    }
    val flatBands = List(session?.dac?.numBands ?: 10) { index ->
        Band(isoFrequencies.getOrElse(index * 3) { 1000 }, 0, 100)
    }

    val scrollState = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) scrollState.animateScrollTo(0) }
    Column(
        Modifier.fillMaxSize().verticalScroll(scrollState)
            .padding(horizontal = 16.dp, vertical = 8.dp).padding(bottom = bottomInset),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        FilledTonalButton(
            onClick = onOpenTuning,
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
        ) { Text("Tune headphones") }
        // Current editor EQ as one quiet row. Primary action is Save;
        // everything else lives in the overflow menu.
        var currentMenu by remember { mutableStateOf(false) }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("In the editor", style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(
                    editor.profileName ?: "Unsaved EQ",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                )
                Text(
                    (when {
                        editor.profileName == null -> ""
                        editor.dirty -> "Modified since it was saved"
                        else -> "Saved"
                    }).let { if (it.isEmpty()) "preamp " else "$it · preamp " } +
                        "${Parameter.Gain.format(editor.preampTenths)} dB",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                )
            }
            Button(onClick = { nameDialog = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(if (editor.profileName != null) "Save changes" else "Save as profile")
            }
            Box {
                IconButton(onClick = { currentMenu = true },
                    modifier = Modifier.semantics { contentDescription = "Current EQ actions" }) {
                    Icon(Icons.Filled.MoreVert, contentDescription = null)
                }
                DropdownMenu(expanded = currentMenu, onDismissRequest = { currentMenu = false }) {
                    DropdownMenuItem(
                        text = { Text("Edit EQ") },
                        onClick = { currentMenu = false; onOpenEq() },
                    )
                    DropdownMenuItem(
                        text = { Text("Copy EQ text") },
                        onClick = {
                            currentMenu = false
                            clipboard.setText(AnnotatedString(editor.toJson()))
                            editor.updateMessage("EQ text copied to the clipboard.")
                        },
                    )
                    DropdownMenuItem(
                        text = { Text("Save EQ file") },
                        onClick = { currentMenu = false; exportFile(editor.toJson()) },
                    )
                    DropdownMenuItem(
                        text = { Text("Share") },
                        onClick = { currentMenu = false; shareText(context, editor.toJson(), "Glacier EQ") },
                    )
                }
            }
        }
        HorizontalDivider(Modifier.padding(vertical = 12.dp))

        var libraryMenu by remember { mutableStateOf(false) }
        SectionTitle("Built-in")
        // Built-in flat profile, as a plain list row.
        Row(
            Modifier.fillMaxWidth().clickable {
                loadTarget = StoredProfile("Flat", 0, bandsToJson(flatBands, 0).toString())
            }.padding(vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("Flat", style = MaterialTheme.typography.titleSmall)
                Text("Built in · all bands 0 dB", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        HorizontalDivider()

        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Saved profiles", style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            Box {
                IconButton(onClick = { libraryMenu = true },
                    modifier = Modifier.semantics { contentDescription = "Library actions" }) {
                    Icon(Icons.Filled.MoreVert, contentDescription = null)
                }
                DropdownMenu(expanded = libraryMenu, onDismissRequest = { libraryMenu = false }) {
                    DropdownMenuItem(
                        text = { Text("Import file") },
                        onClick = { libraryMenu = false; importFile() },
                    )
                    DropdownMenuItem(
                        text = { Text("Paste EQ") },
                        onClick = { libraryMenu = false; pasteDialog = true },
                    )
                    DropdownMenuItem(
                        text = { Text("Refresh") },
                        onClick = { libraryMenu = false; reload() },
                    )
                }
            }
        }
        if (profiles.size > 5) {
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            label = { Text("Search profiles") },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
            trailingIcon = {
                if (query.isNotEmpty()) {
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Filled.Close, contentDescription = "Clear profile search")
                    }
                }
            },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Search profiles" },
        )
        }


        if (shown.isEmpty()) {
            Text(
                if (profiles.isEmpty()) "No saved profiles yet. Save the current EQ, or import one."
                else "No matching profiles. Try another name or clear the search.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(vertical = 16.dp),
            )
            if (profiles.isEmpty()) {
                Row {
                    TextButton(onClick = { importFile() }) { Text("Import file") }
                    TextButton(onClick = { pasteDialog = true }) { Text("Paste EQ") }
                }
            }
            if (query.isNotEmpty()) {
                TextButton(onClick = { query = "" }) { Text("Clear search") }
            }
        }

        shown.forEach { profile ->
            val isCurrent = editor.profileName.equals(profile.name, ignoreCase = true)
            Column {
                Row(
                    Modifier.fillMaxWidth().clickable { loadTarget = profile }
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                profile.name,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                            if (isCurrent) {
                                Spacer(Modifier.width(8.dp))
                                Text("In editor", style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.primary)
                            }
                        }
                        Text(profileSummary(profile), style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                    }
                    Box {
                        IconButton(onClick = { menuFor = profile.name }) {
                            Icon(Icons.Filled.MoreVert, contentDescription = "Actions for ${profile.name}")
                        }
                        DropdownMenu(
                            expanded = menuFor == profile.name,
                            onDismissRequest = { menuFor = null },
                        ) {
                            DropdownMenuItem(
                                text = { Text("Load into editor") },
                                onClick = { menuFor = null; loadTarget = profile },
                            )
                            DropdownMenuItem(
                                text = { Text("Export file") },
                                onClick = { menuFor = null; exportFile(profile.json) },
                            )
                            DropdownMenuItem(
                                text = { Text("Copy EQ text") },
                                onClick = {
                                    menuFor = null
                                    clipboard.setText(AnnotatedString(profile.json))
                                    editor.updateMessage("Copied ${profile.name}.")
                                },
                            )
                            if (session != null && session.dac.supportsRamApply) {
                                DropdownMenuItem(
                                    text = { Text("Apply temporarily to DAC") },
                                    onClick = {
                                        menuFor = null
                                        usb.applyTemporary(session, profile.json) { reading ->
                                            if (session.reading != null &&
                                                reading.bands.size == session.reading!!.bands.size) {
                                                editor.loadReading(reading)
                                            }
                                        }
                                    },
                                )
                            }
                            if (session != null) {
                                DropdownMenuItem(
                                    text = { Text("Save to DAC") },
                                    onClick = { menuFor = null; saveToDacTarget = profile },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text("Rename") },
                                onClick = { menuFor = null; renameTarget = profile },
                            )
                            DropdownMenuItem(
                                text = { Text("Delete") },
                                onClick = { menuFor = null; deleteTarget = profile },
                            )
                        }
                    }
                }
                HorizontalDivider()
            }
        }
        Spacer(Modifier.height(24.dp))
    }

    if (nameDialog) {
        ProfileNameDialog(
            title = if (editor.profileName != null) "Save changes" else "Save EQ as profile",
            initial = editor.profileName ?: "",
            help = "Profiles are stored on this device. Saving with the name of the profile in the editor updates it.",
            onDismiss = { nameDialog = false },
            onConfirm = { name ->
                nameDialog = false
                val saved = store.save(name, editor.toJson())
                reload()
                editor.markSaved(saved.name)
                editor.updateMessage("Saved profile ${saved.name}.")
            },
        )
    }
    renameTarget?.let { target ->
        ProfileNameDialog(
            title = "Rename profile",
            initial = target.name,
            help = "The profile in the editor keeps its current name until you load or save it again.",
            onDismiss = { renameTarget = null },
            onConfirm = { name ->
                renameTarget = null
                runCatching { store.rename(target.name, name) }
                    .onSuccess {
                        reload()
                        editor.updateMessage("Renamed to ${it.name}.")
                    }
                    .onFailure { editor.updateMessage("Could not rename: ${it.message}") }
            },
        )
    }
    deleteTarget?.let { target ->
        ConfirmDialog(
            title = "Delete ${target.name}?",
            body = "This removes the saved profile from this device. The EQ in the editor is unchanged.",
            confirmLabel = "Delete",
            onDismiss = { deleteTarget = null },
            onConfirm = {
                deleteTarget = null
                store.delete(target.name)
                reload()
                editor.updateMessage("Deleted ${target.name}.")
            },
        )
    }
    loadTarget?.let { target ->
        fun loadIt() {
            loadTarget = null
            try {
                val (bands, preamp) = bandsFromJson(JSONObject(target.json))
                editor.load(bands, preamp, target.name, markBaseline = true)
                editor.updateMessage("Loaded ${target.name} into the editor.")
                onOpenEq()
            } catch (e: Exception) {
                editor.updateMessage("Could not load profile: ${e.message}")
            }
        }
        if (editor.dirty) {
            ConfirmDialog(
                title = "Discard unsaved changes?",
                body = "Loading ${target.name} replaces the EQ in the editor. Unsaved changes are lost (Undo can restore them).",
                confirmLabel = "Discard and load",
                onDismiss = { loadTarget = null },
                onConfirm = { loadIt() },
            )
        } else {
            LaunchedEffect(Unit) { loadIt() }
        }
    }
    if (pasteDialog) {
        PasteEqDialog(
            onDismiss = { pasteDialog = false },
            onImport = { text, name ->
                pasteDialog = false
                scope.launch(Dispatchers.IO) {
                    val parsed = runCatching { AppStores.core.parseAutoEqText(text) }
                    withContext(Dispatchers.Main) {
                        parsed.onSuccess { (reading, parsedName, _) ->
                            val profileName = name.takeIf { it.isNotBlank() }
                                ?: parsedName?.takeIf { it.isNotBlank() } ?: "Pasted EQ"
                            val saved = store.save(profileName, bandsToJson(reading.bands, reading.preampTenths).toString())
                            reload()
                            editor.updateMessage("Imported profile ${saved.name}.")
                        }.onFailure { editor.updateMessage("Could not import EQ: ${it.message}") }
                    }
                }
            },
        )
    }
    saveToDacTarget?.let { target ->
        val dac = session?.dac
        if (dac != null && session != null) {
            SaveToDacDialog(
                dac = dac,
                verify = AppStores.settingsOrNull()?.verifyWrites != false,
                onDismiss = { saveToDacTarget = null },
                onConfirm = { slot ->
                    saveToDacTarget = null
                    usb.saveDraft(session, target.json, slot)
                    editor.updateMessage("Writing ${target.name} to ${dac.name}…")
                },
            )
        }
    }
}

@Composable
internal fun ProfileNameDialog(
    title: String, initial: String, help: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit,
) {
    var name by rememberSaveable { mutableStateOf(initial) }
    val trimmed = name.trim()
    val invalid = trimmed.isEmpty() || trimmed.contains('/') || trimmed.contains("\\")
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Profile name") },
                    placeholder = { Text("For example, HD 600 vocal") },
                    singleLine = true,
                    isError = invalid && name.isNotEmpty(),
                    supportingText = {
                        Text(if (invalid) "Enter a name without slash or backslash." else help)
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(enabled = !invalid, onClick = { onConfirm(trimmed) }) { Text("Save profile") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
private fun PasteEqDialog(onDismiss: () -> Unit, onImport: (String, String) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Paste EQ") },
        text = {
            Column {
                Text("Paste AutoEQ-style EQ text to save it as a profile. It does not change the editor.")
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = name, onValueChange = { name = it },
                    label = { Text("Profile name (optional)") }, singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = text, onValueChange = { text = it },
                    label = { Text("EQ text") }, minLines = 4, maxLines = 8,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(enabled = text.isNotBlank(), onClick = { onImport(text, name) }) { Text("Import") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
