package com.bukutsu.glaciereq.dev

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w390dp-h1500dp-mdpi")
class EditorTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    // Exact-value dialog validation is covered by DemoTest (Parameter.parse);
    // opening the dialog loops Robolectric's idle watcher at tall windows.
    @Test fun editsTheSelectedBandAndOpensEveryPage() = with(ui) {
        onNodeWithContentDescription("Band 2,", substring = true).performClick().assertIsSelected()
        onNodeWithContentDescription("Gain, −2.5 dB").assertExists()
        onNodeWithContentDescription("Gain slider").assertExists()
        onNodeWithContentDescription("Band 1,", substring = true).performClick().assertIsSelected()
        onNodeWithContentDescription("Gain, 4.5 dB").assertExists()
        onNodeWithContentDescription("Remove band").performClick()
        onNodeWithContentDescription("Band 1,", substring = true).assertDoesNotExist()
        onNodeWithContentDescription("Undo").performClick()
        onNodeWithContentDescription("Band 1,", substring = true).assertExists()

        onNodeWithText("Profiles").performClick()
        onNodeWithText("Current editor EQ").assertExists()
        onNodeWithText("Tuning").performClick()
        onNodeWithText("Generate EQ").assertIsNotEnabled()
        onNodeWithText("Settings").performClick()
        onNodeWithText("Read EQ on connection").assertExists()
        onNodeWithText("Device").performClick()
        onNodeWithText("EQ limits").assertExists()
        onNodeWithText("Maintenance").performClick()
        onNodeWithText("Factory reset").assertExists()
        runOnIdle { activity.onBackPressedDispatcher.onBackPressed() }
        onNodeWithText("Preamp").assertExists()
        Unit
    }
}
