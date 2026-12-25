package com.bukutsu.glaciereq.dev

import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

@Composable
private fun profileSummary(profile: StoredProfile): String {
    val eq = remember(profile.json) { runCatching { bandsFromJson(JSONObject(profile.json)) }.getOrNull() }
    return eq?.let { (bands, preamp) -> bandSummary(bands, preamp) } ?: "Unreadable profile"
}

@Composable
internal fun ProfilesScreen(
    usb: UsbModel, editor: EditorModel, onOpenEq: () -> Unit,
    resetCounter: Int = 0,
) {
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    val store = remember { AppStores.profiles() }
    var profiles by remember { mutableStateOf(store.load()) }
    var query by rememberSaveable { mutableStateOf("") }
    var nameDialog by remember { mutableStateOf(false) }
    var overwriteName by remember { mutableStateOf<String?>(null) }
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

    val shown = profiles.filter {
        query.isBlank() || it.name.contains(query, ignoreCase = true)
    }
    val flatBands = flatBands(session?.dac?.numBands ?: 10)
    val stored = profiles.any { it.name.equals(editor.profileName, ignoreCase = true) }

    @Composable
    fun CurrentEq(wide: Boolean, modifier: Modifier) {
        Inspector(wide, modifier.then(if (wide) Modifier.verticalScroll(rememberScrollState()) else Modifier)) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            editor.profileName ?: appString(R.string.current_eq), maxLines = 1,
                            overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium,
                        )
                        Text(
                            bandSummary(editor.bands, editor.preampTenths), style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (!stored || editor.dirty) {
                        Badge(appString(if (stored) R.string.unsaved_changes else R.string.not_saved))
                    }
                }
                ResponseGraph(
                    bands = editor.bands, preampTenths = editor.preampTenths,
                    graphMode = AppStores.settingsOrNull()?.graphMode ?: "shape", curves = emptyList(),
                    dac = session?.dac, modifier = Modifier.fillMaxWidth().height(if (wide) 200.dp else 148.dp),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val name = editor.profileName
                    if (stored && name != null) {
                        if (editor.dirty) {
                            PrimaryButton(onClick = { saveCurrentProfile(name) }) { Text(appString(R.string.save_changes)) }
                        }
                        SecondaryButton(onClick = { nameDialog = true }) { Text(appString(R.string.save_as_copy)) }
                    } else {
                        PrimaryButton(onClick = { nameDialog = true }) { Text(appString(R.string.save_as_new_profile)) }
                    }
                }
            }
        }
    }

    val wide = isWideWindow(LocalConfiguration.current)
    val listState = rememberSaveable(saver = LazyListState.Saver) { LazyListState() }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) listState.animateScrollToItem(0) }
    Row(Modifier.fillMaxSize()) {
        LazyColumn(
            Modifier.weight(1f).fillMaxHeight(),
            state = listState,
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            if (!wide) item { CurrentEq(wide = false, Modifier.fillMaxWidth().padding(bottom = 10.dp)) }
            item {
                Row(Modifier.padding(bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    SearchField(query, { query = it }, appString(R.string.search_profiles), Modifier.weight(1f))
                    Spacer(Modifier.width(4.dp))
                    AppIconButton("clipboard-paste", appString(R.string.paste_eq_text), { pasteDialog = true })
                    SecondaryButton(onClick = importFile) { IconLabel("upload", appString(R.string.import_action)) }
                }
            }
            if (query.isBlank()) {
                item {
                    ProfileRow(
                        appString(R.string.flat), appString(R.string.built_in),
                        current = editor.profileName.equals("Flat", ignoreCase = true),
                        onLoad = { loadTarget = StoredProfile("Flat", 0, bandsToJson(flatBands, 0).toString()) },
                    )
                }
            }
            if (shown.isEmpty() && query.isNotBlank()) {
                item {
                    EmptyState("search", appString(R.string.no_matching_profiles)) {
                        SecondaryButton(onClick = { query = "" }) { Text(appString(R.string.clear_search)) }
                    }
                }
            }
            itemsIndexed(shown, key = { index, profile -> profile.name + "#" + index }) { _, profile ->
                ProfileRow(
                    profile.name, profileSummary(profile),
                    current = editor.profileName.equals(profile.name, ignoreCase = true),
                    onLoad = { loadTarget = profile },
                ) {
                    Box {
                        AppIconButton(
                            "dots-three-vertical", appString(R.string.sem_actions_for, profile.name),
                            { menuFor = profile.name },
                        )
                        AppMenu(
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
                }
            }
        }
        if (wide) CurrentEq(wide = true, Modifier.width(INSPECTOR_WIDTH).fillMaxHeight())
    }

    if (nameDialog) {
        ProfileNameDialog(
            title = appString(if (stored) R.string.save_as_copy else R.string.save_as_new_profile),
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
            danger = true,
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

/** A profile in the list. Tapping it loads it into the editor. */
@Composable
private fun ProfileRow(
    name: String, summary: String, current: Boolean, onLoad: () -> Unit, actions: @Composable () -> Unit = {},
) {
    Row(
        Modifier.fillMaxWidth().height(56.dp).clip(MaterialTheme.shapes.small)
            .background(if (current) LocalGlacierColors.current.selected else Color.Transparent)
            .clickable(onClickLabel = appString(R.string.sem_load_into_editor), onClick = onLoad)
            .padding(start = 12.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                summary, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        actions()
    }
}

@Composable
internal fun ProfileNameDialog(
    title: String, initial: String, help: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit,
) {
    var name by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        mutableStateOf(TextFieldValue(initial, TextRange(0, initial.length)))
    }
    val focus = remember { FocusRequester() }
    val trimmed = name.text.trim()
    val invalid = trimmed.isEmpty() || trimmed.contains('/') || trimmed.contains("\\")
    AppDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column {
                OutlinedTextField(
                    colors = fieldColors(),
                    value = name,
                    onValueChange = { name = it },
                    label = { Text(appString(R.string.profile_name)) },
                    placeholder = { Text(appString(R.string.for_example_hd_600_vocal)) },
                    singleLine = true,
                    isError = invalid && name.text.isNotEmpty(),
                    supportingText = {
                        Text(if (invalid) "Enter a name without slash or backslash." else help)
                    },
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            LaunchedEffect(focus) { focus.requestFocus() }
        },
        confirmButton = {
            PrimaryButton(enabled = !invalid, onClick = { onConfirm(trimmed) }) { Text(appString(R.string.save_profile)) }
        },
        dismissButton = { SecondaryButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}

@Composable
internal fun PasteEqDialog(onDismiss: () -> Unit, onImport: (String, String) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf("") }
    AppDialog(
        onDismissRequest = onDismiss,
        title = { Text(appString(R.string.paste_eq)) },
        text = {
            Column {
                Text(appString(R.string.paste_autoeq_style_eq_text_to_save_it_as_a_profi))
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    colors = fieldColors(),
                    value = name, onValueChange = { name = it },
                    label = { Text(appString(R.string.profile_name_optional)) }, singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    colors = fieldColors(),
                    value = text, onValueChange = { text = it },
                    label = { Text(appString(R.string.eq_text)) }, minLines = 4, maxLines = 8,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            PrimaryButton(enabled = text.isNotBlank(), onClick = { onImport(text, name) }) { Text(appString(R.string.import_action)) }
        },
        dismissButton = { SecondaryButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}
