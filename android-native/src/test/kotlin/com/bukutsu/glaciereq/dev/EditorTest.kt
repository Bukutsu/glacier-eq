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
    @Test fun editOnlySelectedBandAndSwitchTabs() = with(ui) {
        onNodeWithText("Preamp").assertExists()
        onNodeWithContentDescription("Band 2,", substring = true).performClick().assertIsSelected()
        onNodeWithText("Band 2", substring = true).assertExists()
        onNodeWithText("-2.5 dB").assertExists()
        onNodeWithContentDescription("Gain slider").assertExists()
        onNodeWithContentDescription("Band 1,", substring = true).performClick().assertIsSelected()
        onNodeWithText("4.5 dB").assertExists()

        onNodeWithContentDescription("Library").performClick()
        onNodeWithText("Saved profiles").assertExists()
        onNodeWithText("In the editor").assertExists()
        onNodeWithContentDescription("Settings").performClick()
        onNodeWithText("Behavior & audio").assertExists()
        runOnIdle { activity.onBackPressedDispatcher.onBackPressed() }
        onNodeWithText("Saved profiles").assertExists()
        onNodeWithContentDescription("Device").performClick()
        onNodeWithText("Simulated TRN Black Pearl").assertExists()
        onNodeWithText("Supported devices").assertExists()
        onNodeWithContentDescription("Library").performClick()
        onNodeWithText("Tuning").performClick()
        onNodeWithText("Headphone tuning").assertExists()
        onNodeWithText("Online measurement database").assertExists()
        onNodeWithContentDescription("EQ").performClick()
        onNodeWithText("Preamp").assertExists()
        Unit
    }
}
