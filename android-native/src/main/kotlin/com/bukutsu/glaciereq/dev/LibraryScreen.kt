package com.bukutsu.glaciereq.dev

import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp

/**
 * Library is where saved work lives: profiles live here, and tuning is a
 * task launched from here into its own full-screen route.
 */
@Composable
internal fun LibraryScreen(
    usb: UsbModel,
    editor: EditorModel,
    onOpenEq: () -> Unit,
    onOpenTuning: () -> Unit,
    bottomInset: androidx.compose.ui.unit.Dp = 0.dp,
    resetCounter: Int = 0,
    importRequest: Int = 0,
    pasteRequest: Int = 0,
) {
    ProfilesScreen(usb, editor, onOpenEq, bottomInset, resetCounter, onOpenTuning, importRequest, pasteRequest)
}
