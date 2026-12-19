package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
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
    onOpenEq: () -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(
                selected = section == "Profiles",
                onClick = { onSectionChange("Profiles") },
                label = { Text("Profiles") },
                modifier = Modifier.weight(1f).semantics { contentDescription = "Profiles" },
            )
            FilterChip(
                selected = section == "Tuning",
                onClick = { onSectionChange("Tuning") },
                label = { Text("Tuning") },
                modifier = Modifier.weight(1f).semantics { contentDescription = "Tuning" },
            )
        }
        Box(Modifier.weight(1f)) {
            if (section == "Tuning") {
                TuningScreen(usb, editor)
            } else {
                ProfilesScreen(usb, editor, onOpenEq)
            }
        }
    }
}
