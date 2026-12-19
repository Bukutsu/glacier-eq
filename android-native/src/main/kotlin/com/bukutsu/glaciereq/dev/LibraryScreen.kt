package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * One destination for everything saved or generated: profiles and tuning
 * sit behind a segmented control instead of two top-level tabs.
 */
@Composable
internal fun LibraryScreen(
    usb: UsbModel,
    editor: EditorModel,
    section: String,
    onSectionChange: (String) -> Unit,
    bottomInset: androidx.compose.ui.unit.Dp = 0.dp,
    resetCounter: Int = 0,
    onOpenEq: () -> Unit,
) {
    val holder = rememberSaveableStateHolder()
    Column(Modifier.fillMaxSize()) {
        SecondaryTabRow(selectedTabIndex = if (section == "Tuning") 1 else 0) {
            Tab(selected = section == "Profiles", onClick = { onSectionChange("Profiles") },
                text = { Text("Profiles") })
            Tab(selected = section == "Tuning", onClick = { onSectionChange("Tuning") },
                text = { Text("Tuning") })
        }
        Box(Modifier.weight(1f)) {
            holder.SaveableStateProvider(section) {
                if (section == "Tuning") {
                    TuningScreen(usb, editor, bottomInset, resetCounter)
                } else {
                    ProfilesScreen(usb, editor, onOpenEq, bottomInset, resetCounter)
                }
            }
        }
    }
}
