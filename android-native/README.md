# Glacier EQ Dev (native Android)

A standalone Kotlin + Jetpack Compose + Material 3 app for Glacier EQ.
Debug builds install as com.bukutsu.glaciereq.dev alongside the previous
Android app; release builds use com.bukutsu.glaciereq and install over it
in place. There is no WebView.

The app talks to supported USB DACs directly: Kotlin owns USB permissions
and the HID transport (in dev/hid), and a small Rust JNI
bridge runs glacier-core sessions for identification, capabilities,
EQ read/write/verify, device controls, response calculation and AutoEQ.

## Screens and navigation

The app follows the desktop's design (src-gpui) in its compact layout. The
five pages are the same: EQ, Tuning, Profiles, Device and Settings, in a tab
bar on phones and in a sidebar from 840 dp. Side panels on wide windows are
cards below the page on phones. Re-tapping the current tab scrolls it to the
top; system Back returns to EQ.

- EQ: response graph (computed by glacier-core) with draggable, numbered
  bands; band picker, the selected band's filter, frequency, gain and Q, and
  the preamp. A number opens a dialog to type an exact value. Removing a band
  switches it off, and adding one switches it back on. A/B plays without EQ
  while held. Curves lists measurements and targets.
- Tuning: headphones (file import, or the downloadable Squig-Rank database),
  target, band count, advanced settings, and Generate EQ with glacier-core.
- Profiles: the EQ in the editor with a preview, and the stored profiles with
  search, import, rename, delete, export and writing to the DAC.
- Device: scan, connect, a simulated TRN Black Pearl, the supported-device
  catalog, and for a connected DAC its specifications, sound controls and
  maintenance.
- Settings: general, appearance, diagnostics (event log) and about.

Design.kt holds the shared controls, named after their counterparts in
src-gpui/src/ui.rs. Colors come from data/glacier-themes.json; the Inter font
and the Phosphor icons from src-gpui/assets. Icons only Android needs are in
src/main/assets/icons.

## Build and test

Tested with JDK 21, Android SDK platform 36 + build-tools 36.0.0, Android
NDK r26b (Linux), and stable Rust.

On the development workstation the toolchain lives outside the repo:
JDK 21 in ~/opt/jdk-21 and the Android SDK in ~/Android/Sdk, with
environment variables in ~/.config/android-toolchain.env (source it or
copy the exports). Setup from scratch:

- Install a JDK 21 (on Fedora: sudo dnf install java-21-openjdk-devel),
  or unpack a Temurin/Corretto 21 tarball anywhere persistent.
- Install the Android command-line tools into $ANDROID_HOME/cmdline-tools/latest,
  then: sdkmanager "platforms;android-36" "build-tools;36.0.0" "platform-tools" "ndk;26.1.10909125"
- Point sdk.dir in android-native/local.properties at the SDK (gitignored).
  Gradle then finds the NDK under the SDK by itself; ANDROID_NDK_HOME
  still takes precedence when set.

Host JNI tests build the bridge for the host OS, so on Linux they need
pkg-config and libudev headers (same as glacier-core).

    rustup target add aarch64-linux-android
    cd android-native
    ./gradlew assembleDebug testDebugUnitTest lintDebug
    adb install -r build/outputs/apk/debug/GlacierNative-debug.apk

The APK is ARM64-only (arm64-v8a). On an x86_64 emulator it runs through
Android ARM translation, which is slow but works. Gradle compiles the
Kotlin HID transport in src/main/kotlin/com/bukutsu/glaciereq/dev/hid/ and
compiles bridge/ (glacier-core over
JNI) with the NDK linker for arm64-v8a. The bridge library uses a 16 KB
page size.

## Verified so far

- Clean debug APK build, Android lint (0 errors), Rust fmt/clippy clean.
- Automated tests: band-session read/edit/commit/readback and lost-write
  rejection through the real JNI bridge against a mocked Walkplay device;
  AutoEQ generation and AutoEQ text parsing through JNI; Black Pearl
  report padding; USB permission deny/retry and stale-callback handling;
  simulated DAC connect/read/edit/save/verify end-to-end; editor
  undo/redo/add/remove; profile store round-trip; full tab navigation.
- Manual emulator run (Android 17, Medium Phone AVD): all five tabs,
  simulated DAC connect, 10-band read and auto-save. No physical phone or DAC
  was involved.

## Not verified yet — required before replacing the shipping app

- Physical Android phones + DACs for every family: permission flows,
  enumerated and numbered reports, Black Pearl padding, restart-on-save
  reconnect, unplug during operations, rotation, TalkBack, large fonts.
  Get consent and back up the original EQ before any physical write;
  verify a changed value by reading back after reconnect.
- Online measurement database download was not exercised against the
  network in automated tests.
- The UI text is English only; the previous app shipped seven languages.
  Localizing the native strings is still outstanding.
- Signed in-place upgrade from the previous release without uninstalling,
  previous-app data migration, and release signing/packaging/rollback in the
  existing release workflow (see docs/release-rehearsal.md).
