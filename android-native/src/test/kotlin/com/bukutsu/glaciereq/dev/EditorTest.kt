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
        if (onAllNodesWithContentDescription("Expand band controls").fetchSemanticsNodes().isNotEmpty()) onNodeWithContentDescription("Expand band controls").performClick()
        onNodeWithText("Preamp").assertExists()
        onNodeWithContentDescription("Band 2,", substring = true).performClick().assertIsSelected()
        onAllNodesWithText("Gain")[0].assertExists()
        onAllNodesWithText("-2.5 dB")[0].assertExists()
        onNodeWithContentDescription("Gain slider").assertExists()
        onNodeWithContentDescription("Band 1,", substring = true).performClick().assertIsSelected()
        onNodeWithText("4.5 dB").assertExists()

        onNodeWithText("Library").performClick()
        onNodeWithText("Saved profiles").assertExists()
        onNodeWithText("In the editor").assertExists()
        onNodeWithContentDescription("Settings").performClick()
        onNodeWithText("Behavior & audio").assertExists()
        runOnIdle { activity.onBackPressedDispatcher.onBackPressed() }
        onNodeWithText("Saved profiles").assertExists()
        onNodeWithText("Device").performClick()
        onNodeWithText("Specifications").assertExists()
        onNodeWithText("EQ limits").assertExists()
        onNodeWithText("Library").performClick()
        onNodeWithText("Tune headphones").performClick()
        onNodeWithText("Tune headphones").assertExists()
        onNodeWithText("Fit options").assertExists()
        runOnIdle { activity.onBackPressedDispatcher.onBackPressed() }
        onNodeWithText("Saved profiles").assertExists()
        onNodeWithText("Equalizer").performClick()
        if (onAllNodesWithContentDescription("Expand band controls").fetchSemanticsNodes().isNotEmpty()) onNodeWithContentDescription("Expand band controls").performClick()
        onNodeWithText("Preamp").assertExists()
        Unit
    }
}
