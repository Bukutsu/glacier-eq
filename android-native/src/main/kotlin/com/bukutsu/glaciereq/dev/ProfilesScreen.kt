package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Headphones
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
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
    val on = if (active != bands.size) " · $active of ${bands.size} bands on" else ""
    return "${bands.size} bands · preamp ${Parameter.Gain.format(preamp)} dB$on"
}

@Composable
internal fun ProfilesScreen(
    usb: UsbModel, editor: EditorModel, onOpenEq: () -> Unit,
    bottomInset: androidx.compose.ui.unit.Dp = 0.dp, resetCounter: Int = 0,
    onOpenTuning: () -> Unit = {},
    importRequest: Int = 0, pasteRequest: Int = 0,
) {
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    val store = remember { AppStores.profiles() }
    var profiles by remember { mutableStateOf(store.load()) }
    val context = LocalContext.current
    var query by rememberSaveable { mutableStateOf("") }
    var nameDialog by remember { mutableStateOf(false) }
    var overwriteName by remember { mutableStateOf<String?>(null) }
    var cardPreview by rememberSaveable { mutableStateOf(false) }
    var renameTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var deleteTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var loadTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var pasteDialog by remember { mutableStateOf(false) }
    var saveToDacTarget by remember { mutableStateOf<StoredProfile?>(null) }
    var menuFor by remember { mutableStateOf<String?>(null) }
    val exportFile = rememberExportLauncher()
    val session = usb.current

    fun reload() { profiles = store.load() }

    // Match the original: refresh when the window regains focus so external
    // profile changes (e.g. files edited elsewhere) show up.
    val lifecycleOwner = androidx.compose.ui.platform.LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) reload()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    fun saveCurrentProfile(name: String) {
        if (name.equals("Flat", ignoreCase = true)) {
            editor.updateMessage("Flat is the built-in flat profile; choose another name.")
            return
        }
        val saved = store.save(name, editor.toJson())
        reload()
        editor.markSaved(saved.name)
        editor.updateMessage("Saved profile ${saved.name}.")
    }

    val importFile = rememberImportLauncher { text, _ ->
        scope.launch(Dispatchers.IO) {
            val parsed = runCatching { AppStores.core.parseAutoEqText(text) }
            withContext(Dispatchers.Main) {
                parsed.onSuccess { (reading, name, warnings) ->
                    // Like the original: an import lands in the editor as an
                    // unsaved EQ, so it can be reviewed, renamed and saved
                    // deliberately instead of silently replacing a profile.
                    val profileName = name?.takeIf { it.isNotBlank() } ?: "Imported EQ"
                    editor.load(reading.bands, reading.preampTenths, profileName)
                    editor.updateMessage(
                        "Imported " + profileName + " into the editor." +
                            if (warnings.isEmpty()) "" else " " + warnings.joinToString(" "),
                    )
                }.onFailure { editor.updateMessage("Could not import EQ: ${it.message}") }
            }
        }
    }
    LaunchedEffect(importRequest) { if (importRequest > 0) importFile() }
    LaunchedEffect(pasteRequest) { if (pasteRequest > 0) pasteDialog = true }

    val shown = profiles.filter {
        query.isBlank() || it.name.contains(query, ignoreCase = true)
    }
    val flatBands = flatBands(session?.dac?.numBands ?: 10)
    val cardState = when {
        editor.profileName == null -> "Unsaved"
        editor.dirty -> "Modified"
        else -> "Saved"
    }
    val transparent = ListItemDefaults.colors(containerColor = androidx.compose.ui.graphics.Color.Transparent)

    val listState = rememberSaveable(saver = LazyListState.Saver) { LazyListState() }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) listState.animateScrollToItem(0) }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        LazyColumn(
            Modifier.widthIn(max = 640.dp).fillMaxSize(),
            state = listState,
            contentPadding = PaddingValues(bottom = bottomInset + 16.dp),
        ) {
            item {
                Surface(
                    color = MaterialTheme.colorScheme.surfaceContainer,
                    shape = MaterialTheme.shapes.large,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)
                        .clickable { onOpenEq() },
                ) {
                    Column {
                        Row(
                            Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(
                                    editor.profileName ?: "Unsaved EQ",
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold, maxLines = 1,
                                )
                                Text(
                                    "$cardState · ${editor.bands.size} bands · preamp ${Parameter.Gain.format(editor.preampTenths)} dB",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1,
                                )
                            }
                            IconButton(onClick = { cardPreview = !cardPreview },
                                modifier = Modifier.semantics {
                                    contentDescription = if (cardPreview) resString(context, R.string.sem_hide_eq_preview) else resString(context, R.string.sem_show_eq_preview)
                                }) {
                                Icon(if (cardPreview) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore,
                                    contentDescription = null)
                            }
                            if (editor.profileName == null || editor.dirty) {
                                TextButton(onClick = { nameDialog = true }) {
                                    Text(if (editor.profileName != null) "Save changes" else "Save")
                                }
                            }
                        }
                        if (cardPreview) {
                            Box(Modifier.padding(horizontal = 16.dp).padding(bottom = 12.dp)) {
                                ResponseGraph(
                                    bands = editor.bands,
                                    preampTenths = editor.preampTenths,
                                    bypassed = false,
                                    graphMode = AppStores.settingsOrNull()?.graphMode ?: "shape",
                                    curves = editor.curves.filter { it.visible },
                                    dac = session?.dac,
                                    selected = -1,
                                    canvasModifier = Modifier.fillMaxWidth().height(140.dp),
                                    interactive = false,
                                    useCurveColors = true,
                                    onSelectBand = {},
                                )
                            }
                        }
                    }
                }
            }
            item {
                ListItem(
                    headlineContent = { Text(appString(R.string.tune_headphones)) },
                    supportingContent = { Text(appString(R.string.generate_an_eq_from_a_headphone_measurement)) },
                    leadingContent = { Icon(Icons.Outlined.Headphones, contentDescription = null) },
                    colors = transparent,
                    modifier = Modifier.clickable { onOpenTuning() },
                )
            }
            item { SectionTitle("Profiles") }
            if (profiles.size > 5) {
                item {
                    Column(Modifier.padding(horizontal = 16.dp)) {
                        FilterField(query, { query = it }, "Search profiles")
                        if (query.isNotBlank()) {
                            Text(
                                "${shown.size} matching profiles",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(top = 4.dp)
                                    .semantics { liveRegion = LiveRegionMode.Polite },
                            )
                        }
                    }
                }
            }
            item {
                ListItem(
                    headlineContent = { Text(appString(R.string.flat)) },
                    supportingContent = { Text(appString(R.string.built_in_all_bands_0_db)) },
                    colors = transparent,
                    modifier = Modifier.clickable(onClickLabel = appString(R.string.sem_load_into_editor)) {
                        loadTarget = StoredProfile("Flat", 0, bandsToJson(flatBands, 0).toString())
                    },
                )
            }
            if (shown.isEmpty()) {
                item {
                    if (profiles.isEmpty()) {
                        EmptyState(
                            title = "No saved profiles",
                            body = "Save the EQ in the editor, or import a file.",
                            icon = Icons.Outlined.FolderOpen,
                        ) {
                            TextButton(onClick = { importFile() }) { Text(appString(R.string.import_file)) }
                            TextButton(onClick = { pasteDialog = true }) { Text(appString(R.string.paste_eq_text)) }
                        }
                    } else {
                        EmptyState(
                            title = "No matching profiles",
                            body = "Try another name.",
                        ) {
                            TextButton(onClick = { query = "" }) { Text(appString(R.string.clear_search)) }
                        }
                    }
                }
            }
            itemsIndexed(shown, key = { index, profile -> profile.name + "#" + index }) { _, profile ->
                val isCurrent = editor.profileName.equals(profile.name, ignoreCase = true)
                ListItem(
                    headlineContent = { Text(profile.name, maxLines = 1) },
                    supportingContent = {
                        Text(
                            (if (isCurrent) "In the editor · " else "") + profileSummary(profile),
                            maxLines = 1,
                        )
                    },
                    trailingContent = {
                        Box {
                            IconButton(onClick = { menuFor = profile.name },
                                modifier = Modifier.semantics {
                                    contentDescription = resString(context, R.string.sem_actions_for, profile.name)
                                }) {
                                Icon(Icons.Filled.MoreVert, contentDescription = null)
                            }
                            DropdownMenu(
                                expanded = menuFor == profile.name,
                                onDismissRequest = { menuFor = null },
                            ) {
                                if (session != null) {
                                    DropdownMenuItem(
                                        text = { Text(appString(R.string.save_to_dac)) },
                                        onClick = { menuFor = null; saveToDacTarget = profile },
                                    )
                                    if (session.dac.supportsRamApply) {
                                        DropdownMenuItem(
                                            text = { Text(appString(R.string.apply_temporarily_to_dac)) },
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
                                    HorizontalDivider()
                                }
                                DropdownMenuItem(
                                    text = { Text(appString(R.string.rename)) },
                                    onClick = { menuFor = null; renameTarget = profile },
                                )
                                DropdownMenuItem(
                                    text = { Text(appString(R.string.copy_eq_text)) },
                                    onClick = {
                                        menuFor = null
                                        runCatching {
                                            val (bands, preamp) = bandsFromJson(JSONObject(profile.json))
                                            clipboard.setText(AnnotatedString(AppStores.core.autoEqText(bands, preamp)))
                                            editor.updateMessage("Copied ${profile.name}.")
                                        }.onFailure {
                                            editor.updateMessage("Could not copy ${profile.name}: ${it.message}")
                                        }
                                    },
                                )
                                DropdownMenuItem(
                                    text = { Text(appString(R.string.export_file)) },
                                    onClick = {
                                        menuFor = null
                                        runCatching {
                                            val (bands, preamp) = bandsFromJson(JSONObject(profile.json))
                                            exportFile(AppStores.core.autoEqText(bands, preamp))
                                        }.onFailure {
                                            editor.updateMessage("Could not export ${profile.name}: ${it.message}")
                                        }
                                    },
                                )
                                HorizontalDivider()
                                DropdownMenuItem(
                                    text = { Text(appString(R.string.delete)) },
                                    onClick = { menuFor = null; deleteTarget = profile },
                                )
                            }
                        }
                    },
                    colors = transparent,
                    modifier = Modifier.clickable(onClickLabel = appString(R.string.sem_load_into_editor)) {
                        loadTarget = profile
                    },
                )
            }
        }
    }

    if (nameDialog) {
        ProfileNameDialog(
            title = if (editor.profileName != null) "Save changes" else "Save EQ as profile",
            initial = editor.profileName ?: "",
            help = "Profiles are stored on this device. Saving with the name of the profile in the editor updates it.",
            onDismiss = { nameDialog = false },
            onConfirm = { name ->
                nameDialog = false
                if (profiles.any { it.name.equals(name, ignoreCase = true) } &&
                    !name.equals(editor.profileName, ignoreCase = true)
                ) {
                    overwriteName = name
                } else {
                    saveCurrentProfile(name)
                }
            },
        )
    }
    overwriteName?.let { name ->
        ConfirmDialog(
            title = "Replace existing profile?",
            body = "\"$name\" already exists. Saving will replace it.",
            confirmLabel = "Replace",
            onDismiss = { overwriteName = null },
            onConfirm = { overwriteName = null; saveCurrentProfile(name) },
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
            confirmColor = MaterialTheme.colorScheme.error,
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
                    label = { Text(appString(R.string.profile_name)) },
                    placeholder = { Text(appString(R.string.for_example_hd_600_vocal)) },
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
            TextButton(enabled = !invalid, onClick = { onConfirm(trimmed) }) { Text(appString(R.string.save_profile)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}

@Composable
internal fun PasteEqDialog(onDismiss: () -> Unit, onImport: (String, String) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(appString(R.string.paste_eq)) },
        text = {
            Column {
                Text(appString(R.string.paste_autoeq_style_eq_text_to_save_it_as_a_profi))
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = name, onValueChange = { name = it },
                    label = { Text(appString(R.string.profile_name_optional)) }, singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = text, onValueChange = { text = it },
                    label = { Text(appString(R.string.eq_text)) }, minLines = 4, maxLines = 8,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(enabled = text.isNotBlank(), onClick = { onImport(text, name) }) { Text(appString(R.string.import_action)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}
