package com.bukutsu.glaciereq.dev

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

internal fun readTextFromUri(context: Context, uri: Uri): String? {
    val text = context.contentResolver.openInputStream(uri)?.use { input ->
        val limit = 1024 * 1024 + 1
        val buffer = ByteArray(limit)
        var read = 0
        while (read < limit) {
            val count = input.read(buffer, read, limit - read)
            if (count < 0) break
            read += count
        }
        buffer.copyOf(read).toString(Charsets.UTF_8)
    } ?: return null
    return if (text.length > 1024 * 1024) null else text
}

@Composable
internal fun rememberImportLauncher(onText: (String, String?) -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            val displayName = runCatching {
                context.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
            }.getOrNull()
            readTextFromUri(context, uri)?.let { onText(it, displayName) }
        }
    }
    return { launcher.launch(arrayOf("*/*")) }
}

@Composable
internal fun rememberExportLauncher(): (String) -> Unit {
    val context = LocalContext.current
    var pending by remember { mutableStateOf("") }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) {
            context.contentResolver.openOutputStream(uri)?.use { it.write(pending.toByteArray()) }
        }
    }
    return { text ->
        pending = text
        launcher.launch("glacier-eq.txt")
    }
}

internal fun shareText(context: Context, text: String, title: String) {
    val intent = Intent(Intent.ACTION_SEND)
        .setType("text/plain")
        .putExtra(Intent.EXTRA_SUBJECT, title)
        .putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(intent, title))
}

@Composable
internal fun SettingSwitchRow(
    title: String, checked: Boolean, onChange: (Boolean) -> Unit, help: String? = null, note: String? = null,
    enabled: Boolean = true,
) {
    SettingRow(
        title, Modifier.toggleable(value = checked, role = Role.Switch, enabled = enabled, onValueChange = onChange),
        help = help, note = note,
    ) { AppSwitch(checked, enabled = enabled) }
}

@Composable
internal fun ConfirmDialog(
    title: String, body: String, confirmLabel: String, onDismiss: () -> Unit, onConfirm: () -> Unit,
    danger: Boolean = false,
) {
    AppDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(body) },
        confirmButton = {
            if (danger) DangerButton(onClick = onConfirm) { Text(confirmLabel) }
            else PrimaryButton(onClick = onConfirm) { Text(confirmLabel) }
        },
        dismissButton = { SecondaryButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}

/** A setting with a few choices: side by side when they are short, else a dropdown. */
@Composable
internal fun ChoiceRow(
    label: String, options: List<String>, selectedIndex: Int, help: String? = null, enabled: Boolean = true,
    onSelect: (Int) -> Unit,
) {
    SettingRow(label, help = help) {
        if (options.sumOf { it.length } <= 18) {
            Segmented(options, selectedIndex, onSelect, enabled = enabled)
        } else {
            SelectField(
                "$label, ${options.getOrElse(selectedIndex) { "" }}", options, selectedIndex, onSelect,
                Modifier.width(184.dp), enabled = enabled,
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DeviceDetailsSheet(
    title: String,
    sections: List<Pair<String, List<Pair<String, String>>>>,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = LocalGlacierColors.current.popover) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
            sections.forEach { (name, rows) ->
                Heading(name)
                Facts(rows)
            }
        }
    }
}

// stringResource from androidx.compose.ui:ui does not resolve on this
// toolchain's compile classpath, so resolve through the context directly.
@SuppressLint("LocalContextGetResourceValueCall")
@Composable
internal fun appString(@androidx.annotation.StringRes id: Int): String =
    LocalContext.current.getString(id)

@SuppressLint("LocalContextGetResourceValueCall")
@Composable
internal fun appString(@androidx.annotation.StringRes id: Int, vararg args: Any): String =
    LocalContext.current.getString(id, *args)

/** Resource lookup for semantics lambdas, which run outside composition. */
internal fun resString(context: Context, @androidx.annotation.StringRes id: Int, vararg args: Any): String =
    context.getString(id, *args)
