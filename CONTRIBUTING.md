# Contributing

Thanks for contributing to Glacier EQ.

## Issues

- For a bug report, include reproduction steps, your device and OS, and any relevant logs.
- For a feature request, explain the use case. Small UI fixes and focused refactors are easier to review.

## Pull requests

1. Fork the repository and create a feature branch from `main`.
2. Follow the setup below, then run `npm run verify` and `npm run verify:rust`
   before pushing. CI uses these commands too, but a local pass does not check
   every platform build or deployment step.
3. Run `npm run build` before pushing. It builds WASM, checks TypeScript, and
   creates the Vite production build.
4. Keep the change focused. One clear change is easier to review.
5. If you changed the Rust backend, run `cargo fmt` and `cargo check` first.

## Releasing

Releases are tag-driven: push a `vX.Y.Z` tag and the `Release` workflow verifies
the tag against `package.json`, `src-tauri/Cargo.toml`, and
`src-tauri/tauri.conf.json`, runs `npm run verify` plus `npm run verify:rust`,
builds Linux, Windows and Android, and publishes the release once every gate
passes. Add a matching `## [X.Y.Z]` section to `CHANGELOG.md` first; the
workflow extracts it for the release notes and falls back to a placeholder if
it is missing. There is no macOS build; macOS users use the web app.

Because the tag publishes, test before tagging: verify APK signing and upgrade
from the previous signed Android release without uninstalling, using a
`vX.Y.Z-rc.N` prerelease tag. Confirm profiles and settings survive. Record
emulator and physical-device checks separately.

Before tagging:
- Resolve confirmed release findings and record remaining hardware/platform gaps.
- Run both verification commands and both frontend builds.
- Move the relevant Unreleased notes into the versioned changelog section.
- Check the working tree after verification.

Source tests, browser checks, and physical device checks are separate evidence.
A successful dummy-DAC run does not establish USB reliability. Record the DAC,
firmware when known, platform, and operation for physical tests.

## Development setup

Install Node.js LTS (22.18+ on 22.x, or 24.11+), npm, and Rust stable. Use `npm ci` to install the locked
JavaScript dependencies, including the project's `wasm-pack`.

For Linux native development and workspace Rust checks, install the packages
used by the [release workflow](./.github/workflows/release.yml). On Debian/Ubuntu:

```sh
sudo apt-get install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev patchelf libudev-dev pkg-config
```

### Verification

On a fresh clone:

```sh
npm ci
rustup target add wasm32-unknown-unknown
npm run verify
npm run verify:rust
```

`npm run verify` builds WASM before checking translations, TypeScript, unit
tests, and the E2E tests, so it also works without the gitignored
`src/wasm_pkg`. Standalone
`npm run typecheck` needs `npm run wasm:build` first; rebuild after changing the
Rust WASM API.

For a small change, run the E2E tests against the web app:

```sh
npm run test:e2e
```

Playwright starts `npm run dev:web` and also serves a production web build
from `dist-e2e/`, since that build uses Preact instead of React. Device specs
run only against the dev server, where the simulated DAC exists. Run full
verification before pushing; the E2E tests do not check types, translations, or Rust.

To build and test the same artifact as [GitHub Pages](./.github/workflows/deploy.yml),
run these commands from the repository root. You do not need the Linux Tauri
packages for this path.

```sh
npm ci
rustup target add wasm32-unknown-unknown
npx playwright install chromium
VITE_BASE_PATH=/glacier-eq/ npm run build:web
npm run verify:web
```

`verify:web` runs the unit tests and checks the already built `dist-web/` at
`/glacier-eq/`, including offline reload. It does not rebuild the artifact.

### Running the app

- Web: `npm run dev:web` builds WASM and starts Vite at
  `http://localhost:1420`.
- Desktop: `npm run tauri -- dev` starts the native app and its desktop
  frontend. `npm run dev:desktop` alone starts only the frontend.
- Production: `npm run build:web` builds the web app. It opens the built app
  in Playwright's Chromium to prerender the first screen, so run
  `npx playwright install chromium` once;
  `npm run build:desktop` builds only the desktop frontend into `dist/`. Use
  `npm run tauri -- build` for native bundles.

`npm run bench:3g` builds the hosted web app and measures a cold and repeat
load over simulated Fast 3G (`npm run bench:3g -- slow3g` for Slow 3G). Run it
before and after changes to startup code, dependencies, or the service worker.

The backend is selected at build time: Vite's `web` mode uses WebHID/WASM;
other modes use Tauri IPC. Use the package scripts rather than bare `vite`
when testing the web app.

Development builds have a **Connect simulated DAC** button on Device
(Settings on compact layouts). It connects without opening USB authorization.
Use it to test the editor without hardware, then choose a model under
**Protocol / model preview**. The simulator is not available in production
and does not test real HID transport.

### Android

Install JDK 17, Android SDK command-line tools, and the SDK/NDK packages pinned
in the [Android release job](./.github/workflows/release.yml). Set `JAVA_HOME`,
`ANDROID_HOME`, and `NDK_HOME` to your installations; `NDK_HOME` must point to
the NDK version directory, not the SDK root.

Run `npm run android:doctor` to inspect the environment, then
`npm run android:dev` with a device or emulator connected.
`npm run android:apk` builds a debug APK. The Android scripts update the
checked-in Gradle project and apply the native overlays; do not commit build
outputs, generated API files, or signing files. Release APK builds also require
the signing overlay and keystore described in the release workflow.

Before an Android release, record which checks ran on an emulator and which
ran on a physical phone. Use a spare DAC and safe listening levels for write
tests; emulator and dummy-device results do not verify USB transport.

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
  focus returns to its opener. Repeat after rotation.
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

New UI text needs translation entries in every supported locale. Run
`npm run locales:extract` and `npm run check:locales` after updating text.

Compact layout applies to narrow desktop windows too, not just phones.
JavaScript uses `MOBILE_QUERY` in `src/lib/tabs.ts`; matching CSS queries must
stay in sync with it. Keep viewport width/height separate from pointer type:
a small desktop window still has a fine pointer.

For layout changes, check:
- 320 × 740 and 390 × 844 phone portrait sizes with a coarse pointer;
- 844 × 390 phone landscape with a coarse pointer;
- 720 × 500 with a fine pointer, the native window's current minimum;
- 850px and 851px widths on either side of the compact-layout boundary;
- 1340 × 800 desktop with a fine pointer.

Use the dummy DAC to check connected, disconnected, and busy states, plus
expanded disclosures and scrolling. Automated tests do not prove that browser
layout or native WebView rendering is correct.

When adding a theme, run both verification commands. Web settings validation
uses the UI theme list directly, and native validation keeps its own list.
Check that the theme survives saving and loading on both runtimes.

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
- Open and close Filter response repeatedly in WebKit as well as Chromium.
  Check both graph domains, resize, theme changes, and reduced motion.
- In the CLI, use `GLACIER_TRACE=1` for HID TX/RX logs. Keep command output and
  diagnostic stderr separate, and review logs before sharing.

## Code style

- TypeScript: use strict mode, type-only imports, and `unknown` at external boundaries. `npm run typecheck` checks the web and desktop app sources.
- CSS: use sharp corners (`border-radius: 0`). Add rounded corners only when the platform requires them, such as `pointer: coarse` thumb controls.
- Rust: follow the existing patterns in the crate being changed.
