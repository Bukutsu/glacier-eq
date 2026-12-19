# Glacier EQ Dev (native Android)

A standalone Kotlin + Jetpack Compose + Material 3 app for Glacier EQ.
It installs alongside the shipping Tauri app as com.bukutsu.glaciereq.dev
and does not replace it. There is no Tauri runtime and no WebView.

The app talks to supported USB DACs directly: Kotlin owns USB permissions
and the HID transport (shared with the Tauri plugin), and a small Rust JNI
bridge runs glacier-core sessions for identification, capabilities,
EQ read/write/verify, device controls, response calculation and AutoEQ.

## Screens and navigation

Three top-level destinations (EQ, Library, Device) in a floating pill
navigation bar on phones, switching to a rail on wider windows. Only
the active destination shows its label; the others are icon-only.
Settings sits behind the gear in the header. Library holds Profiles
and Tuning behind a segmented control. Switching destinations
animates; re-tapping the active destination resets its scroll
position; system Back returns to EQ.

- EQ: a graph-first supporting-pane editor. The response graph (computed by
  glacier-core, shape/level modes, bypass in its header) stays on top with
  draggable band points, preamp and band strip; the selected-band inspector
  below it (beside it on wide windows) edits one parameter at a time
  (Frequency/Gain/Q) with slider and exact-value dialog, plus
  type/enable in the inspector header and reset/remove in its menu.
  Undo/redo, import, export and reset also live in that menu; Save is
  a FAB above the navigation bar. A quiet restore banner appears when
  an unfinished draft exists, and curve overlays are managed from the
  Curves dialog.
- Library/Tuning: measurement and target pickers (file import), online measurement
  database download and search (Squig-Rank curves), band count, treble
  smoothing, optimizer steps, sample rate, generate EQ with glacier-core,
  review before applying to the editor.
- Library/Profiles: current-EQ card with save/save-as, library stored on-device
  with search, import file or paste, rename, delete, export/copy/share,
  built-in flat profile, load into editor (with discard confirmation),
  apply temporarily to DAC RAM, save profile directly to DAC.
- Device: scan/connect/disconnect, simulated TRN Black Pearl for trying
  read/edit/save without hardware, searchable supported-device catalog
  (80 models from glacier-core), overview (published specs, EQ limits,
  USB ids), sound controls per family (Walkplay utility, SNOWSKY Melody
  presets/banks, FiiO JA11, Cayin RU3, original Dawn Pro), maintenance
  (reset EQ, reset controls, factory reset).
- Settings: behavior (auto-read, verify after writing, live apply in RAM,
  ISO frequency snapping, graph visibility, open-on-attach via a USB
  device-filter alias), appearance (Material You system theme plus the
  named themes from the previous app, graph mode), diagnostics (in-app
  event log with search, level filter, copy/share report), about with
  project links and APK update note. Settings persist on-device.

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
shared HID transport from ../tauri-plugin-hid/android/src/main/java/transport/
without the Tauri plugin classes, and compiles bridge/ (glacier-core over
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
  simulated DAC connect and 10-band read, exact-value dialog including
  invalid-input rejection. No physical phone or DAC was involved.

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
  WebView data migration, and release signing/packaging/rollback in the
  existing release workflow. The shipping Tauri app and its pipeline stay
  intact until these gates pass.
