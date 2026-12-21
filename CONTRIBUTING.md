# Contributing

Thanks for contributing to Glacier EQ.

The tree ships three stacks built on the shared `glacier-core` Rust library:

- Desktop: the GPUI app in `src-gpui/` (Linux and Windows).
- Web: the same GPUI app compiled to WebAssembly with
  `src-gpui/scripts/build-web.sh`, deployed to GitHub Pages.
- Android: the standalone native Compose app in `android-native/`, using
  the JNI bridge in `android-native/bridge/`.

## Issues

- For a bug report, include reproduction steps, your device and OS, and any relevant logs.
- For a feature request, explain the use case. Small UI fixes and focused refactors are easier to review.

## Pull requests

1. Fork the repository and create a feature branch from `main`.
2. Follow the setup below, then run the verification commands for the stack
   you touched (root workspace, GPUI desktop/web, and/or Android) before
   pushing. CI uses the same commands, but a local pass does not check every
   platform build or deployment step.
3. Keep the change focused. One clear change is easier to review.
4. If you changed Rust code, run `cargo fmt` and the clippy/test commands
   for that workspace first.

## Releasing

Releases are tag-driven: push a `vX.Y.Z` tag and the `Release` workflow
verifies the tag against `src-gpui/Cargo.toml`, runs the root and GPUI
verification steps plus the updater signing-key check, builds the GPUI Linux
and Windows desktop apps and the signed native Android APK, and publishes
the release once every gate passes. The `Deploy to GitHub Pages` workflow
deploys the GPUI web build for the same tag. Add a matching `## [X.Y.Z]`
section to `CHANGELOG.md` first; the workflow extracts it for the release
notes and falls back to a placeholder if it is missing. There is no macOS
desktop build; macOS users use the web app in Chrome or Edge.

Because the tag publishes, test before tagging: verify APK signing and upgrade
from the previous signed Android release without uninstalling, using a
`vX.Y.Z-rc.N` prerelease tag. Confirm profiles and settings survive. Record
emulator and physical-device checks separately.

Before tagging:
- Resolve confirmed release findings and record remaining hardware/platform gaps.
- Run the verification commands below for every stack the release touches.
- Move the relevant Unreleased notes into the versioned changelog section.
- Check the working tree after verification.

Source tests, browser checks, and physical device checks are separate evidence.
A successful simulated-device run does not establish USB reliability. Record
the DAC, firmware when known, platform, and operation for physical tests.

## Development setup

Install Rust stable, plus (only for the stacks you touch):

- Web build: the `wasm32-unknown-unknown` Rust target and a `wasm-bindgen`
  CLI matching `Cargo.lock` (`build-web.sh` tells you the exact
  version to install).
- Android: JDK 17 and the Android SDK/NDK packages pinned in the
  `native-android` job of the release workflow (NDK 26.1.10909125,
  platform android-36). Set `JAVA_HOME`, `ANDROID_HOME` and
  `ANDROID_NDK_HOME` accordingly; `ANDROID_NDK_HOME` must point to the
  NDK version directory, not the SDK root.

For Linux GPUI development, install the packages used by CI. On Debian/Ubuntu:

`@sh
sudo apt-get install libwayland-dev libxkbcommon-dev libudev-dev \
  libfontconfig1-dev pkg-config
`@

### Verification

Root workspace (`glacier-core`):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

GPUI desktop and web:

```sh
cargo test --locked --manifest-path src-gpui/Cargo.toml
cargo clippy --all-targets --locked --manifest-path src-gpui/Cargo.toml -- -D warnings
bash src-gpui/scripts/build-web.sh
```

Agents driving the desktop UI should use `src-gpui/scripts/agent-drive.sh`
(`--help` prints the protocol) so the app never takes the user's focus.

Android:

```sh
cd android-native
./gradlew assembleDebug testDebugUnitTest
```

### Running the app

- Desktop: `cargo run --release --manifest-path src-gpui/Cargo.toml` starts
  the native GPUI app. See `src-gpui/packaging/README.md` for AppImage and
  NSIS bundles.
- Web: `bash src-gpui/scripts/build-web.sh` builds `src-gpui/web-dist/`;
  serve that directory over HTTP (for example `python3 -m http.server`
  inside it) and open it on localhost or another secure context, which
  WebHID requires. Production deploys that directory to GitHub Pages under
  `/glacier-eq/`.
- Android: `./gradlew installDebug` from `android-native/` with a device
  or emulator connected.

Debug builds have a simulated DAC (the GPUI simulation view, and the Android
simulator screens) that connects without opening USB authorization. Use it to
test the editor without hardware. The simulator does not test real HID
transport.

### Android

Do not commit build outputs or signing files (`keystore.properties`, the
keystore). Release signing comes from the `KEYSTORE_BASE64` /
`KEYSTORE_PASSWORD` secrets in CI (see the `native-android` job in the
release workflow); release builds install in place over the previous Android
app.

Before an Android release, record which checks ran on an emulator and which
ran on a physical phone. Use a spare DAC and safe listening levels for write
tests; emulator and simulated-device results do not verify USB transport.

- Upgrade from the previous signed release without uninstalling. Check saved
  profiles, theme, target selections, and settings. A fresh install should
  have no target curves selected. Relaunch with a saved light theme and check
  that the editor uses it immediately, without a second logo screen.
- Enter negative gain and preamp values with both decimal points and commas.
  Check frequency, Q, profile naming, and search with the keyboard open.
  Invalid numeric text must not be partially parsed. A blank-area tap should
  close the keyboard; scrolling should not. Buttons should work on the first tap.
- Edit EQ offline, background the app, then force-stop it. Relaunch, restore
  the unfinished EQ, and check Undo. Also test Discard. Recovery must never
  automatically connect to or write to a DAC.
- Press Back with the keyboard open, then with a dialog open. Check that the
  keyboard closes first, the next Back dismisses only the top dialog, and
  focus returns to the opener. Repeat after rotation.
- Swipe vertically from a slider thumb and from the space beside it. Check
  for accidental adjustments and verify that Undo reverses any change.
  Also release a drag outside its slider and cancel a gesture. One Undo should
  reverse a completed drag; cancellation should restore its starting value.
  Test this on a physical phone before changing native slider gestures.
- With a real DAC, background/resume while connected and unplug during read,
  apply, verification, and disconnect. Check that errors are visible, stale
  results do not replace the editor, and reconnection never replays a write.
  The Walkplay core can rewrite once within the same transaction after a
  verified EQ mismatch; this is separate from reconnect recovery.

## UI changes

GPUI UI text lives in the JSON catalogs under `src-gpui/locales/` (8
languages). Add new keys to every locale; the GPUI app falls back to English
for missing entries, but shipped catalogs should be complete. Android strings
live in `android-native/src/main/res/values*/strings.xml`.

For layout changes, check:
- 320 x 740 and 390 x 844 phone portrait sizes;
- 844 x 390 phone landscape;
- 720 x 500 desktop window (the GPUI minimum size);
- 1340 x 800 desktop.

Use the simulated DAC to check connected, disconnected, and busy states, plus
expanded disclosures and scrolling. Automated tests do not prove that browser
layout or native rendering is correct.

When adding a theme, run the GPUI and Android verification commands. Check
that the theme survives saving and loading on every stack.

## Device and editor regressions

- Exercise silently dropped reports, not just transport errors. Reset success
  and rollback-restored messages must be backed by matching readback.
- While a reset confirmation is open, replace or disconnect the device.
  Confirming must not write to the replacement. Repeated clicks must not queue
  another reset; maintenance owns the shared operation slot before confirmation.
- Read an unmatched DAC EQ, close and reopen without editing, and check that
  no unfinished draft appears. Edit it, reopen, and check that recovery is
  offered. Restoring must never connect or write.
- Load Default EQ, edit it, then Restore default. One confirmation should
  reload the built-in and adopt its clean baseline. Undo should recover the edit.
- Open and close Filter response repeatedly in the GPUI web build as well as
  the desktop app. Check both graph domains, resize, theme changes, and
  reduced motion.
- In the CLI, use `GLACIER_TRACE=1` for HID TX/RX logs. Keep command output and
  diagnostic stderr separate, and review logs before sharing.

## Code style

- Rust: follow the existing patterns in the crate being changed. In
  `src-gpui`, every scrolling region must go through the shared scroll
  helper (`src-gpui/scripts/check-scrolling.sh` enforces this).
- Kotlin: follow the existing patterns in `android-native`.
