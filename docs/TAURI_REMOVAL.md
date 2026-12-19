# Final Tauri removal — checklist

Status: **preparation only. Do not execute this checklist yet.**

This document inventories every Tauri trace in the tree at `origin/main`
(commit `96dda594fd83db73c42a586dbf18223326cf4763`) and orders the deletion
steps for the final removal PR. Three replacement efforts are still in
flight, and Tauri remains the shipping desktop/Android shell until each one
is merged and proven (see Gates). Deleting Tauri code before its
replacement is proven would leave a platform with no working build.

## Snapshot

- Base: `origin/main` @ `96dda59` ("docs: make the README screenshot
  background transparent").
- 487 tracked files. Excluding lockfiles, **98 files / 592 lines** contain
  the word `tauri` (case-insensitive): 285 lines in `src-tauri/`, 104 in
  `src/`, 54 in `.github/`, 46 in `tauri-plugin-hid/`, 36 in
  `tauri-plugin-material-you/`, 14 in `scripts/`, the rest spread over
  `package.json`, `vite.config.ts`, `PKGBUILD`, `Cargo.toml`, `.gitignore`,
  `CONTRIBUTING.md`, `CHANGELOG.md`, `glacier-core/` comments, and docs.
- Lockfiles: `Cargo.lock` has 66 `tauri` lines; `package-lock.json` has 50.
  Both are regenerated, never hand-edited, in the removal PR.
- `README.md` contains no `tauri` mention at `origin/main` (its release/
  macOS wording still needs a pass once replacements ship — see step 13).

## Gates — all three must pass first

No deletion step below starts until **every** gate is merged *and* proven.
Each gate supersedes the part of Tauri it replaces; partial removal (for
example deleting the Android Tauri project while the web build is the only
proven replacement) is not an accepted intermediate state.

### Gate A — standalone web build

Branch: `chore/standalone-web-build`.

- [ ] Merged to `main`.
- [ ] Deployed from GitHub Pages (`deploy.yml` on `main`/tag) and the live
      site at https://bukutsu.github.io/glacier-eq/ loads and works:
      WebHID connect/read/write against a real DAC in Chrome/Edge, offline
      PWA install + service-worker cache, prerendered first screen.
- [ ] `npm run verify` (web) green on the deployed commit.

### Gate B — standalone native Android Compose app

Branch: `spike/native-android-ui` (lands as `android-native/`; that
directory does **not** exist at `origin/main`).

- [ ] Merged to `main`.
- [ ] Physical USB read **and** write verified on a real phone with a real
      DAC (emulator/dummy-DAC results do not count), including attach
      prompt, background/resume, and unplug during read/write.
- [ ] Signed **in-place upgrade** over the last Tauri release APK without
      uninstalling: same `applicationId` (`com.bukutsu.glaciereq`) and same
      signing certificate, and existing **settings, profiles, and traces
      preserved** (the Tauri app stored them under its app-data dir via
      `src-tauri/src/profiles.rs` / `settings.rs`; the native app must read
      or migrate that data). Fresh install starts with no target selected.
- [ ] Release signing/keystore handling in CI proven for the native build
      (replaces the Tauri Android overlay + `KEYSTORE_*` flow).

### Gate C — GPUI desktop

Branch: `spike/gpui-desktop`, PR #51 (lands as `src-gpui/`; that directory
does **not** exist at `origin/main`).

- [ ] Merged to `main` (not merely merged as a spike).
- [ ] Windows **and** Linux packaging proven: installer/AppImage (or their
      GPUI-era equivalents) built in CI, launch, and a real DAC
      read/write cycle on each OS.
- [ ] Tauri-to-GPUI data/update path verified: an installed Tauri build
      settings/profiles are preserved or migrated, and the update story is
      explicit — existing Tauri installs cannot auto-update to a GPUI
      binary via the Tauri updater, so the removal release notes must say
      how users move (manual download, one-time migration, or a final
      Tauri release that points at the GPUI build).
- [ ] The features Tauri plugins currently provide have GPUI equivalents or
      are consciously dropped: single-instance, window state, clipboard,
      file dialogs, updater, decorum snap-layout titlebar (Windows),
      Linux elevated HID helper / udev install flow.

## Inventory at `origin/main`

### 1. `src-tauri/` — 88 tracked files, delete wholesale in step 8

- Config: `tauri.conf.json` (identifier `com.bukutsu.glaciereq`, updater
  pubkey + endpoint, bundles `deb`/`rpm`/`appimage`, window config, CSP
  asset hosts) and `tauri.macos.conf.json` overlay.
- `Cargo.toml` — package `glacier-eq` v0.20.0; deps `tauri`,
  `tauri-build`, `tauri-plugin-dialog/fs/clipboard-manager/window-state/`
  `updater/single-instance/decorum/opener`, path deps on both local plugins.
- `build.rs` — `tauri_build::build()`; also embeds `GLACIER_UDEV_SHA256`
  (the udev-rules digest logic moves with the GPUI/Linux packaging) and
  the Android 16 KB page-size link arg.
- `capabilities/default.json`, `capabilities/desktop.json` — permissions
  for dialog, clipboard, material-you, hid, updater, window, decorum.
- `src/` (11 files): `main.rs` (incl. `--hid-helper` entry), `lib.rs`
  (builder, plugin registration, ~50-command `invoke_handler`, `open_url`),
  `device_commands.rs`, `profiles.rs`, `settings.rs` (app-data
  `settings.json`), `diagnostics.rs`, `fsutil.rs`, `hid_helper.rs`
  (Linux privileged transport), `udev.rs`, `updater.rs`
  (`get_update_support`/`restart_app`), `state.rs`.
- `icons/` — 25 files: desktop PNG/ico/icns set plus the full Android
  mipmap set. Salvage any still needed by `android-native/`/`src-gpui/`
  packaging *before* deleting (see step 1); `PKGBUILD` currently installs
  the 32/64/128/256 PNGs from here.
- `icon-manifest.json`, `.gitignore` (`/gen/schemas`).
- `gen/android/` — 44 tracked files: the generated Gradle project
  (`build.gradle.kts` x3 incl. `buildSrc` `BuildTask.kt`/`RustPlugin.kt`,
  `gradlew*`, wrapper jar/properties, `settings.gradle`), generated
  `MainActivity.kt` (`TauriActivity`), `AndroidManifest.xml`, launcher
  resources/mipmaps/themes, `usb_device_filter.xml`, `file_paths.xml`.

### 2. Local Tauri plugins — delete in step 9 (salvage logic first)

- `tauri-plugin-hid/` — 15 files: Rust plugin (`desktop.rs` hidapi,
  `mobile.rs`), Android `HidPlugin.kt`, permissions. Its behaviour must
  already exist in `android-native/`/`src-gpui/`/`glacier-core` by then.
- `tauri-plugin-material-you/` — 19 files: dynamic-color / system-bar /
  startup-splash plugin (`MaterialYouPlugin.kt`, `StartupHandoff.kt`,
  autogenerated permission TOMLs + schema). Note it is a path dependency of
  `src-tauri` only — it is **not** a root workspace member.

### 3. Frontend bindings and desktop mode — steps 3-5

- Deps in `package.json`: `@tauri-apps/api`, `plugin-updater`,
  `plugin-clipboard-manager` (dependencies) and `cli` (devDependency),
  all under the `tauri-apps` scope.
- `src/lib/backend/tauri.ts` — the Tauri IPC backend behind the
  `glacier-eq/backend` alias (`invoke`/`listen`/`emit`, clipboard, save/
  open dialogs, `open_url`).
- `vite.config.ts` — `runtime = mode === "web" ? "web" : "tauri"` picks the
  backend file; `TAURI_DEV_HOST` env; fixed-port/HMR and `src-tauri`
  watch-ignore comments for `tauri dev`. (Port `1420` itself stays: the web
  dev server uses it too.)
- `tsconfig.json` — default `glacier-eq/backend` path points at
  `tauri.ts`; `tsconfig.desktop.json` excludes `web.ts`/`wasm.ts`;
  `tsconfig.web.json` overrides the path to `web.ts`.
- `src/lib/platform.ts` — `__TAURI_INTERNALS__` global declaration and
  `isTauri()`.
- `src/lib/titlebar.ts` — `tauri-apps/api/window` controls, touch drag
  (`data-tauri-drag-region`), decorum snap overlay invocation.
- `index.html` — titlebar markup (`data-tauri-drag-region`,
  `data-window-action` buttons) and the `html:not(.native-titlebar)` /
  `native-android-boot` boot CSS. `public/boot-theme.js` — the
  `__TAURI_INTERNALS__` Android boot-logo branch.
- `src/styles/titlebar.css` — all `html.native-titlebar` / `.windows` /
  `.linux` / `.macos` titlebar rules.
- `src/main.tsx` — `isTauri()` branches: `native-titlebar` class +
  titlebar wiring, production context-menu/keyboard suppression, and the
  service-worker exclusion for `tauri.localhost`.
- `isTauri()` call sites to collapse onto the web/native behaviour:
  `src/app/App.tsx` (profiles-on-disk),
  `src/components/ui/FileImportButton.tsx`,
  `src/features/device/components/DeviceChooser.tsx`,
  `useDeviceEvents.ts` and `useDevicePolling.ts` (direct
  `tauri-apps/api/core` imports), `useDeviceSession.ts`,
  `useMelodyWorkspace.ts`, `ProfilesView.tsx`, `SettingsView.tsx`
  (update card gate, Android-only rows), `useThemeSync.ts`
  (`tauri-apps/api/window` theme query + change listener).
- Updater UI: `src/features/settings/hooks/useAppUpdate.ts`
  (`tauri-apps/plugin-updater`, mirrors `src-tauri/src/updater.rs`) and
  `UpdateSection.tsx`, rendered only under `isTauri()`. Remove with the
  plugin, or repoint at a GPUI updater if the web frontend is reused there.
- Locale label: `settings.json` desktop key = "Desktop (Tauri)" (line 104)
  in all 8 locales (en de es fr ja pt-BR th zh-CN). The locales themselves
  are kept (below); only this string changes.
- Comment-only mentions to reword (no behaviour):
  `src/lib/backend/web.ts` ("Tauri Command Mock Routing", parity notes),
  `src/lib/asyncContext.ts`, `src/lib/externalLinks.ts`, `src/types.ts`,
  `src/features/diagnostics/lib/diagnostics.ts`,
  `src/features/settings/lib/theme.ts`,
  `src/features/traces/lib/onlineDb.ts`,
  `src/app/components/AppEffects.tsx`.
- `e2e/titlebar.spec.ts` — stubs `__TAURI_INTERNALS__` and drives the
  Tauri window commands + decorum snap overlay. Delete with the titlebar.

### 4. `package.json` scripts — step 5

`tauri`, `dev:desktop`, `build:desktop`, `android:doctor` (`tauri
info`), `android:init`, `android:prepare`, `android:dev`,
`android:run`, `android:apk`, `android:apk:release`,
`android:apk:split`; `typecheck` runs both web and desktop tsconfigs.
Replacement scripts come from the merged replacement branches — the
removal PR deletes/repoints, it does not invent new entry points.

### 5. Cargo workspace — step 10

Root `Cargo.toml` members are `glacier-core`, `src-tauri`,
`tauri-plugin-hid`. Remove the latter two; regenerate `Cargo.lock`.
`glacier-core` itself has no Tauri dependency — only four
comment/mention lines to reword (`glacier-core/Cargo.toml` description,
`src/lib.rs`, `src/device/mod.rs`, `src/eq/mod.rs`: "reusable from
Tauri…").

### 6. Scripts and packaging — step 11

- `scripts/ensure-android-project.mjs` — regenerates/patches
  `src-tauri/gen/android` (overlay, signing checks).
- `scripts/android/` — `MainActivity.kt` (`TauriActivity` +
  `StartupHandoff`), `themes.xml`, `usb-attach-launcher.xml`,
  `usb_device_filter.xml` overlays. The USB-attach intent/filter concepts
  must already be ported into `android-native/` (Gate B) before deleting.
- `scripts/android-app/build.gradle.kts` — `tauri.properties`,
  `tauri.build.gradle.kts` include, versionCode from Tauri properties.
- `scripts/make-update-manifest.mjs` — builds the Tauri updater
  `latest.json` feed (`.sig` signatures, AppImage/NSIS targets).
- `PKGBUILD` — `npm run tauri -- build`, WebKitGTK/AppIndicator deps,
  icons installed from `src-tauri/icons/`. Rewrite around the GPUI build;
  keep the `glacier-eq-cli` build and udev install. `glacier-eq.install`
  has no Tauri trace and stays.

### 7. GitHub workflows — step 12 (replacement jobs land with Gates A–C)

- `.github/workflows/release.yml` (47 `tauri` lines):
  - `check-tag`: requires `TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)` secrets;
    reads version from `src-tauri/Cargo.toml` and `tauri.conf.json`.
  - `verify`: `libwebkit2gtk-4.1-dev` etc. "Linux Tauri dependencies";
    rust-cache workspaces lists `src-tauri|tauri-plugin-hid|`
    `tauri-plugin-material-you`; `npx tauri signer sign` key check
    against the pubkey in `tauri.conf.json`.
  - `frontend`: builds the *desktop* frontend (`build:desktop`,
    `tsconfig.desktop.json` in the cache key) for the Tauri bundles.
  - `desktop`: `tauri-apps/tauri-action` x2 (Linux AppImage, Windows
    NSIS cross-build via `cargo-xwin`), Tauri NSIS stub/plugin seeding,
    `~/.cache/tauri` linuxdeploy cache, `release-config.json`
    (`createUpdaterArtifacts`), `.sig` asset checks.
  - `android`: `rm -rf src-tauri/gen/android` + `android:prepare`, icons
    copied from `src-tauri/icons/android/`, `tauri android build`,
    `shared-key: tauri-android`, keystore written into the generated
    project, APKSigner verification of the Tauri-built APK.
  - `release`: updater signature verification against the
    `tauri.conf.json` pubkey; `make-update-manifest.mjs` step generates
    `latest.json`.
- `.github/workflows/test-build.yml` — whole file is
  `npx tauri build --bundles nsis` for `test/**` branches.
- `.github/workflows/deploy.yml` — installs "Linux Tauri dependencies"
  (`libwebkit2gtk-4.1-dev`, …) the Pages build does not need, rust-cache
  workspaces lists the Tauri crates, and its tag check reads
  `src-tauri/Cargo.toml` + `tauri.conf.json` versions.
- Secrets retirement: `TAURI_SIGNING_PRIVATE_KEY` /
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` are deleted from repo settings only
  after the last Tauri release is published (Gate C update path); the
  Android `KEYSTORE_*` secrets transfer to the native build.

### 8. Ignore rules, desktop metadata, docs — steps 2 and 13

- `.gitignore` lines 51–56, 61–62, 79: `src-tauri/gen/**`,
  `tauri-plugin-material-you/android/build/`,
  `tauri-plugin-hid/permissions/**`, `src-tauri/gen/schemas/`,
  `tauri-plugin-material-you/android/.tauri/`. Also line 77: `/docs/`
  ignores this very document — the removal PR must add an exception
  (un-ignore `docs/`, then re-ignore everything except this file) so the
  checklist stays tracked without force-adding.
- `desktop/com.bukutsu.glaciereq.metainfo.xml` line 3 — comment referencing
  `bundle.linux.appimage.files` in `tauri.conf.json`; reword when the GPUI
  AppImage packaging replaces it. `desktop/glacier-eq.desktop` has no
  Tauri trace and is kept/repointed at the GPUI binary.
- `CONTRIBUTING.md` — release version sources (`src-tauri/Cargo.toml`,
  `tauri.conf.json`), Linux `libwebkit2gtk-4.1-dev` setup, "Desktop:
  `npm run tauri -- dev`", "other modes use Tauri IPC", Android
  `android:doctor/dev/apk` flow, dual-runtime theme checks.
- `CHANGELOG.md` — 3 historical mentions (native opener, service-worker
  removal from "Tauri builds", Tauri-native icon paths). **Do not rewrite
  history**; these stay and are allowlisted in the grep audit. Add one new
  entry for the removal itself.
- `README.md` — no `tauri` string today; update the download/macOS lines
  to describe the GPUI/native apps once they ship.

## Explicitly kept

- `glacier-core/` — the shared Rust core (device protocols, EQ/AutoEQ,
  profiles, CLI `glacier-eq-cli`, WASM bindings). Only its four
  Tauri-mention comments are reworded.
- `src/` — the web frontend, minus the Tauri-only pieces in section 3
  (`src/lib/backend/tauri.ts`, `src/lib/titlebar.ts`, titlebar
  CSS/markup, `isTauri()` branches, updater hook).
  `src/lib/backend/web.ts` and `wasm.ts` stay and become the only backend.
- `android-native/` — the standalone Compose app from Gate B (does not
  exist at `origin/main`; kept because it is the Android replacement).
- `src-gpui/` — the GPUI desktop app from Gate C / PR #51 (does not exist
  at `origin/main`; kept because it is the desktop replacement).
- `src/locales/` — all 41 locale files across 8 languages; only the
  `desktop: "Desktop (Tauri)"` label is renamed.
- `target_references/` — 11 reference-curve text files, untouched.
- Also untouched in spirit: `udev/69-glacier-eq.rules`, `desktop/` entry
  files, `assets/`, `public/` (PWA icons/manifest), `tests/`, `e2e/`
  (except `titlebar.spec.ts`), `scripts/` offline/prerender/locale
  tooling, `LICENSE`, and the `CHANGELOG.md` history.

## Ordered deletion steps for the final removal PR

Execute in order, in one PR (or a short stack), only after Gates A–C.
Each step keeps the tree buildable where possible; steps 1–3 are the
safety gate.

0. **Confirm gates.** Re-verify Gate A (Pages deployed), Gate B (physical
   USB read/write + signed in-place upgrade preserving
   settings/profiles/traces), Gate C (GPUI Windows+Linux packaging +
   Tauri-to-GPUI data/update path) on the exact commits being merged.
   Record the last Tauri release tag, the updater pubkey from
   `tauri.conf.json`, and the Android signing-certificate fingerprint.
1. **Salvage shared assets.** Copy any still-needed icons/branding out of
   `src-tauri/icons/` and `src-tauri/gen/android/.../res/` into
   `android-native/` / `src-gpui/` packaging (or confirm the replacements
   already carry their own), and confirm the udev-rules digest logic has a
   home in the GPUI Linux build (from `src-tauri/build.rs`).
2. **Fix `.gitignore`.** Remove the Tauri/plugin entries (section 8) and
   add the `/docs/` exception so this checklist is tracked normally.
3. **Frontend decoupling.** Delete `src/lib/backend/tauri.ts` and
   `src/lib/titlebar.ts`; point `glacier-eq/backend` (Vite alias +
   `tsconfig.json`) at `web.ts` unconditionally; delete
   `tsconfig.desktop.json` and fold `tsconfig.web.json` into the base
   config; remove `TAURI_DEV_HOST`/runtime selection from
   `vite.config.ts`; strip `isTauri()`, `__TAURI_INTERNALS__`, the
   titlebar markup/CSS, `native-android-boot`, and every `isTauri()`
   branch listed in section 3; delete `e2e/titlebar.spec.ts`; rename the
   `desktop` locale label in all 8 locales; reword comment-only mentions.
   Web build + unit/E2E tests must pass at this commit.
4. **Updater UI.** Remove `useAppUpdate.ts`/`UpdateSection.tsx` (or their
   Tauri-plugin parts) with the `plugin-updater` dependency (Gate C
   defines any GPUI-side replacement).
5. **npm dependencies + scripts.** Remove `tauri-apps/api`,
   `plugin-clipboard-manager`, `plugin-updater`, `tauri-apps/cli`;
   delete the `tauri`/`dev:desktop`/`build:desktop`/`android:*` scripts
   and the desktop half of `typecheck` (section 4); regenerate
   `package-lock.json`.
6. **Android scripts.** Delete `scripts/ensure-android-project.mjs`,
   `scripts/android/`, `scripts/android-app/` (section 6) once Gate B
   native project is the only Android build.
7. **Confirm replacements carry their own project files.**
   `android-native/` and `src-gpui/` must be self-contained (build
   files, manifests, icons) before the trees they replace are deleted.
8. **Delete `src-tauri/`.** Whole directory (section 1), including
   `gen/android/` and `capabilities/`. This is the point of no return —
   land it only with steps 1–6 already green.
9. **Delete the local plugins.** `tauri-plugin-hid/` and
   `tauri-plugin-material-you/` (section 2) once their behaviour is
   confirmed inside the replacements (Gate B/C checklists).
10. **Cargo workspace.** Drop `src-tauri` and `tauri-plugin-hid` from
    root `Cargo.toml` members; regenerate `Cargo.lock`; reword the four
    `glacier-core` comments. Workspace metadata/checks for the remaining
    crates must pass.
11. **Packaging scripts.** Delete `scripts/make-update-manifest.mjs`;
    rewrite `PKGBUILD` around the GPUI build (drop WebKitGTK deps and
    `src-tauri/icons/` paths, keep `glacier-eq-cli` + udev).
12. **Workflows.** Rewrite `release.yml` (version sources, no
    `TAURI_SIGNING_*`/`tauri signer`, no `tauri-action`, no
    desktop-frontend job, no Tauri Android job, no `latest.json` step)
    using the jobs Gates A–C already introduced; delete `test-build.yml`
    or repoint it at the GPUI test build; clean `deploy.yml` (drop the
    Tauri Linux-deps step, Tauri crates from rust-cache workspaces, and
    the `src-tauri` version reads). Retire the `TAURI_SIGNING_*` secrets
    after the final Tauri release.
13. **Docs.** Update `CONTRIBUTING.md`, `README.md`, and the
    `desktop/*.xml` comment (section 8); add the `CHANGELOG.md` removal
    entry; keep this file (it is the audit trail) — optionally move/rename
    it to past-tense in the same PR, but do not delete it in the removal PR
    so the grep audit below has its one allowlisted document.

## Final verification checklist

All must pass on the removal PR branch before merge.

### No-Tauri grep audit

Allowlisted: this file (`docs/TAURI_REMOVAL.md`) and historical
`CHANGELOG.md` entries only. Git history itself is history, not a trace.

- [ ] `git grep -i -n tauri -- . :!docs/TAURI_REMOVAL.md :!CHANGELOG.md`
      prints nothing.
- [ ] `git grep -E -n '__TAURI|TAURI_|@tauri-apps|src-tauri|tauri-plugin|data-tauri|isTauri|native-titlebar' -- . :!docs/TAURI_REMOVAL.md :!CHANGELOG.md`
      prints nothing.
- [ ] `git ls-files | grep -i tauri` prints nothing (no Tauri-named
      paths, including regenerated lockfile package names).
- [ ] `grep -i tauri Cargo.lock package-lock.json` prints nothing.

### Clean builds with no Tauri tooling installed

Fresh clone/container: no `tauri-apps/*` in `node_modules`, no
`tauri`/`cargo-tauri` binary, no WebKitGTK Tauri dependencies installed
for the sake of the app.

- [ ] Web: `npm ci && npm run build:web` (and `npm run verify`) succeeds;
      the built app connects to a real DAC over WebHID.
- [ ] Android: `android-native/` builds and signs with its documented
      Gradle commands; the signed APK installs **in place** over the last
      Tauri release on a physical phone with settings, profiles, and
      traces intact, and reads/writes a real DAC over USB.
- [ ] Desktop: `src-gpui/` builds on Windows and Linux with the merged
      branch documented commands (`cargo build`/`cargo test` for the GPUI
      crate plus its packaging steps); data from a Tauri install is
      preserved/migrated and the update path from Gate C works as tested.
- [ ] `glacier-core` CLI still builds: `cargo build --release -p glacier-core --bin glacier-eq-cli`.

### Behaviour spot-checks (the things Tauri silently provided)

- [ ] External links open in the system browser (web, GPUI, Android).
- [ ] Clipboard copy/paste, file save/open dialogs, and downloads work
      without the Tauri dialog/fs/clipboard plugins.
- [ ] System theme (auto/light/dark) paints correctly on first frame in
      the web build and both native apps (former window-theme listener).
- [ ] Linux: udev install/status flow and unprivileged HID access still
      work; the packaged app does not bundle a stale `libwayland-client`.
- [ ] No regression in the web PWA: service worker registers, offline
      relaunch works, no `tauri.localhost` assumptions remain.

