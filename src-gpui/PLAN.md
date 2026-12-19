# Desktop GPUI migration plan

Status: spike branch `spike/gpui-desktop`. Scope: **desktop only** (Linux and
Windows). The hosted web app and the Android app stay on React/Tauri for now;
`glacier-core` remains the shared domain crate. Nothing here replaces the Tauri
desktop build until the exit criteria below are met.

The spike is its own Cargo workspace (`src-gpui`) so the root Tauri/web
`Cargo.lock` and `npm run verify:rust` stay untouched. It joins the root
workspace in phase 1 together with the GPUI Linux build dependencies in CI.

This plan exists because several apps migrated Tauri UI to GPUI in 2026 (Cap,
GitVolt, Rhythm, Muxflow). Their write-ups agree on what goes wrong. We work
around each of those failure modes instead of rediscovering them.

## What went wrong elsewhere, and our rule

| Failure mode from migrated apps | Our rule |
|---|---|
| Big-bang rewrite; a second UI cannot ship for months. | Keep the Tauri desktop app shippable. Grow `src-gpui` as a separate crate; switch only at parity. Do not touch web/Android UI code for this. |
| Rebuilding what the browser gave for free: text fields, IME, selection, menus, scroll views, focus, keyboard navigation. Cap wrote ~2.7k lines of text-field code and shipped with keyboard navigation incomplete. | Use GPUI Kit 1.0 components for every standard control (inputs, buttons, sliders, switches, menus, title bar, icons, theme). Do not hand-roll a text field or menu. Custom drawing is limited to the EQ graph and other genuinely custom widgets, and each gets keyboard/accessibility support in the same slice. |
| Small ecosystem and pre-1.0 churn (GPUI 0.2 → 0.3 changed platform APIs; Zed libraries are partly GPL; Muxflow had to rebuild its editor). | Pin exact GPUI / GPUI Kit versions in one place. Keep UI primitives behind our small `src-gpui` modules. Prefer GPUI Kit over extra crates. Budget a migration pass for every version bump. GPL-3.0-only is fine with GPUI Kit (Apache-2.0), but check any new dependency. |
| Windows font/text and Linux graphics surprises (soft text, WebKit/Vulkan compatibility). | Each slice is checked on Linux Wayland **and** X11 and on Windows (native runner or Windows VM). Keep the AppImage rule that host Mesa/Wayland libraries are not bundled. Require `xdg-desktop-portal` for native dialogs on Linux. |
| Updater, installer and CI were an afterthought. | Design packaging in phase 4, but keep it in mind now: same identifier (`com.bukutsu.glaciereq`) and data directories as the Tauri app, stable minisign/update feed, and a tested Tauri→GPUI update path or a documented one-time reinstall. Windows release builds need Direct3D shaders (native runner or precompiled `GPUI_SHADERS_DIR` for `cargo-xwin`). |
| No hot reload; slower UI iteration. | Keep slices small, put pure logic in unit-tested modules, and rely on `cargo run --manifest-path src-gpui/Cargo.toml` for visual checks. Do not rely on CSS-style live reload. |
| Accessibility treated as a later cleanup. | Every interactive element gets a role, accessible name and keyboard path when it is added. Run a tab/arrow-key pass and, before cutover, a screen-reader pass (Narrator on Windows, Orca on Linux). |
| Performance claims become folk wisdom. | Measure idle CPU, memory and startup against the current Tauri build on the same machine. No polling loops or always-on animation timers. Nothing repaints while hidden. Record before/after numbers in the PR. |
| Two UIs drift; data gets lost. | Share `glacier-core`, the locale JSON catalogs and a single source for theme tokens. Keep settings/profiles formats unchanged. Keep a parity checklist in this document; the React desktop UI is not deleted until every checked item works in GPUI. |

## Architecture

```
             glacier-core  (domain: EQ math, protocols, profiles, AutoEQ)
              /                          \
             v                            v
   glacier-eq-gpui (new)           src-tauri (Android + Tauri desktop)
   src-gpui, separate workspace     adapter over the same services
   GPUI Kit 1.0 for now
             ^
             |
   desktop service crate (phase 1, extracted from src-tauri):
   device HID transport, udev/polkit helper, profiles/settings paths,
   diagnostics, updater checks.
```

- `src-gpui` only holds views, interaction and platform glue. It calls domain
  and service crates directly; no JSON IPC, no Tauri commands, no React bridge.
- Phase 0 may call `glacier-core` directly for response curves. Phase 1
  extracts the Tauri-free device/persistence services so both GPUI and Tauri
  adapters use one implementation, not two.
- GPUI Kit's `TitleBar`, `Root`, theme registry, icons and widgets are the
  default. Our own painting lives in `graph.rs` (EQ response graph only).

## Phases and exit criteria

### Phase 0 — walking skeleton (this branch)

- New standalone workspace crate `src-gpui` (package `glacier-eq-gpui`),
  pinned GPUI Kit.
- Custom window: 1340×800 (860×560 minimum), transparent 32 px title-bar
  overlay matching titlebar.css (Linux 22 px round controls, drag region,
  double-click zoom, window menu).
- Faithful desktop EQ workspace ported from the TS source and CSS:
  - 192 px sidebar with waveform brand, EQ/Tuning/Profiles/separator/
    Device/Settings nav and the Offline / No DAC connected footer.
  - Header with 22 px profile title, Offline · Profile: saved status,
    undo/redo/export icon buttons and the primary Connect DAC button.
  - Graph card with the absolute Curves 0 + toolbar, gutter axis labels
    (dB / Hz) and the canvas graph: pastel palette, 0.15 fill to 0 dB, all
    band curves (0.22 / active 0.6), combined #8498ed curve, 24 px numbered
    handles with 2 px card border and 0.55 band-colour active halo. Demo
    preset matches the README AKG EO-IG955 frequencies/gains and preamp -5 dB.
  - Preamp card with 128 px mono number stepper, dB unit, zero-marked slider.
  - Filter bands card: collapsible header with `10/10` count, band chips
    (coloured index + compact frequency), Add filter chip when a band is
    disabled, empty state ("No bands yet. The EQ is flat." + limit + Add band),
    band editor header, delete action, GPUI Kit filter Select, mono number
    steppers for Frequency Hz / Gain dB / Q, 0..1000 log-mapped
    Frequency/Q sliders and zero-marked Gain slider.
- Functional controls: band selection, band add/remove, filter type change,
  number typing/stepping, slider edits, graph drag (+ Shift Q drag),
  wheel gain (+ Shift wheel Q), arrow-key edits, collapse toggle and a
  50-snapshot Undo/Redo history shared by every edit path.
- UI copy comes from the existing shared `src/locales/*/*.json` catalogs
  through `src-gpui/src/i18n.rs` (namespace keys, `{{arg}}` interpolation,
  `_one`/`_other` plurals, English fallback). `GLACIER_LANGUAGE` or the
  system `LANG` selects the language; a Settings picker is still pending.
- Glacier Tokyo Night tokens live in the embedded GPUI Kit JSON; typography
  uses the original stack (Noto Sans / Noto Sans Mono on Linux, Segoe UI /
  Consolas on Windows), 13 px labels, 6/10 px radii and flat controls.
- Unit tests for core response/mapping helpers and i18n catalogs.
- Exit: `cargo fmt --check`, `cargo check --manifest-path src-gpui/Cargo.toml`,
  unit tests pass; the window opens on Wayland/X11 and the controls visibly
  change the curve; existing Tauri/web workspace checks are unaffected.

#### Phase 0 verification (Linux / KDE Plasma)

- Builds with stable Rust 1.100.1, `gpui` 0.3.0, `gpui-kit` 1.0.0.
- `cargo fmt --manifest-path src-gpui/Cargo.toml -- --check`,
  `cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets --locked -- -D warnings`
  and `cargo test --manifest-path src-gpui/Cargo.toml --locked` (12 tests)
  pass. The root `cargo metadata --locked` is unchanged and passes because
  the root workspace and its lockfile were not modified.
- Launches on Wayland (KDE Plasma) and on X11 (XWayland). On Linux the window
  needs `window_decorations: Some(WindowDecorations::Client)`; otherwise the
  compositor draws a second title bar above the app.
- A 1340×800 GPUI screenshot was compared against the live TS web app
  rendered by Firefox at the same 1340×800 viewport; sidebar/header/card
  geometry, typography and colour tokens line up with the TS layout.
- GPUI Kit's in-process driver (`--features driver`,
  `GPUI_KIT_DRIVER=stdin|socket:<path>`) was used to drive the real window:
  filter Select (Low shelf → Bell, Undo restores Low shelf), frequency
  stepper with default ISO snapping (28 → 31 up, 28 → 20 down),
  slider centres (Frequency 630, Q 1.73, Gain 0.00, Preamp 0.00), band
  removal + Add filter, remove all 10 bands → empty state → Add band → Undo
  returns to the empty state, wheel gain (+0.1 / −0.1), pointer drag snapped
  to 50 Hz, Shift-drag Q 0.52 → 0.74, graph arrow keys (Right 28 → 31,
  Shift-Up +1.0 dB), collapse/expand (collapsed header becomes 48 px wide row
  with chips hidden), and Undo/Redo across all of those paths.
- Runtime German smoke test via `GLACIER_LANGUAGE=de`: navigation, header
  actions, accessibility names, steppers and band labels come from the
  shared locale catalogs (plural keys and interpolation included).
- Still missing for literal 100% TS parity: Tuning/Profiles/Device/Settings
  pages, dialogs/toasts/context menus; Export/Connect DAC/Curves/Add-curve
  remain visual-only; compact <851 px layout is not ported. The profile
  title/Offline/saved flags are still local demo state; only the Tokyo Night
  theme JSON exists and tokens are not yet sourced from the shared CSS theme
  definitions; window-control accessible names are still English.
  Native GPUI text shaping/rasterisation cannot be bit-for-bit identical to
  WebKit/Chromium; layout, geometry, tokens and control anatomy follow the
  TS UI. Q values in the demo preset are still partly inferred from the
  README screenshot (bands 1 and 5 are known: 0.52 and 1.10).
- Known Linux spike limit: the driver's `screenshot` command reports
  `render_to_image not implemented for this platform`; use a compositor
  screenshot (e.g. KDE Spectacle) or GPUI's headless renderer for visual
  checks. No Windows build was run here; that remains a phase 0/1 gate.
- Local Fedora 45 build needed development packages that are not in this
  repo's Debian CI list: `pkgconf-pkg-config libudev-devel fontconfig-devel
  freetype-devel libxml2-devel wayland-devel libxkbcommon-devel
  libxkbcommon-x11-devel libxcb-devel libXau-devel libffi-devel expat-devel`
  (plus a working Vulkan/GL driver at runtime). On Ubuntu CI the GPUI step
  will need the GPUI/GPUI Kit prerequisites in addition to the Tauri ones.

#### Progress log — shared shell slices

- **Shared catalog/theme foundation**: `i18n.rs` loads all 8 shared locale
  catalogs (namespace keys, interpolation, plural rules, English fallback);
  `assets/glacier-themes.json` and `src/themes.rs` are checked-in static theme
  definitions mirrored from the TS CSS custom properties for all 8 desktop
  themes (no generator step required). All scrolling goes through the shared
  `design::v_scroll` helper (visible scrollbar, bounded-height invariant
  documented on the helper); `scripts/check-scrolling.sh` bans raw GPUI
  overflow scrolling, and the headless harness in `src/headless_tests.rs`
  (`cargo test headless_scroll`, GPUI test platform — no display or window)
  verifies Tuning scrolling at short heights in both layouts, graph-legend
  placement above the plot, and draft-popover anchoring under its chip.
  Theme selection updates both GPUI Kit controls and custom-painted surfaces,
  with Auto following window appearance. `settings.rs` reads/writes the same
  `settings.json` shape/location as Tauri (atomic write, lock, extra fields,
  temp `GLACIER_EQ_HOME` support) and persists language/graph view in the
  flattened extra area Tauri preserves.
- **Settings screen** ported: configuration layout, section navigation,
  General (language picker, read-on-connect, verify, live apply disabled
  offline, ISO snapping, floating preview, show graph), Appearance (theme
  select, Shape/Level segmented row), Diagnostics (Linux udev status/install/
  remove via pkexec with confirm modal, diagnostics-log row, shortcut list),
  About (version/platform/hardware/license, links, note). Language and theme
  changes apply immediately and persist. Still missing: update section,
  diagnostics log modal, udev guide fallback details.
- **Profiles screen** ported against real `glacier-core::profiles::ProfileStore`
  data: Default EQ synthetic profile + on-disk profiles, search/filter, load
  with dirty-confirm, save as new/overwrite confirm, save existing, delete with
  confirm, rename modal, refresh, open folder, Paste AutoEQ from clipboard,
  import .txt via native prompt, copy AutoEQ, export .txt via native prompt,
  read-only graph preview, Copy/Export/Edit EQ actions. Still missing:
  full import save/editor-only modal with filter preview/overwrite selector,
  filter date in list metadata (not localized), and profile save-target DAC
  actions (offline).
- **Device screen (offline editor)** ported from DeviceView: offline summary
  card with Connect DAC / Connect simulated DAC actions (visual only pending
  backend), offline specifications list, note. Connected DAC controls,
  chooser modal, simulated DAC, maintenance and device-control panels remain.
- **Tuning screen** ported: built-in target curves from `target_references`
  parsed/normalized at 1 kHz, dashed target trace + EQ curve graph, target
  import, measurement import, band stepper, advanced smoothing/steps/rate
  selects, AutoEQ via `glacier-core::autoeq::run_autoeq` into an unsaved
  editor profile, disabled Generate state and destination note. Still missing:
  online measurement database/AddTraceModal, trace management modal, warnings
  presentation, and background/non-blocking AutoEQ execution.
- **Editor state corrected to the real default**: fresh editor starts with
  Default EQ (flat, 10 disabled bands), uses DESKTOP_DAC_CAPS ranges
  (gain ±10 dB, Q 0.1–20, preamp −16..+6), Shape/Level response modes, and
  profile-driven header title/status. Shared confirm modal covers destructive
  actions; profiles/rename use native prompts.
- **Curves popover + traces**: the graph toolbar's Curves button now opens a
  popover with measurement/target groups, search, checkbox toggles, removable
  measurements and custom targets, and an add-file action; active targets
  draw dashed behind the response and visible measurements draw in plot
  colours. Tuning and EQ share active/visible trace state and target selection
  updates the graph. Add-curve currently classifies an imported curve
  file into measurement/target heuristically instead of opening the full
  AddTraceModal database/import dialog.
- **Global shortcuts + toast feedback**: app-level keystroke interceptor handles
  Ctrl/Cmd+Z, Shift+Z/Y redo, Ctrl/Cmd+S save/profile form, Ctrl/Cmd+Shift+R
  reset confirmation, and Escape to dismiss confirm/rename popovers; header
  Export writes AutoEQ text via the native path prompt. Toast notifications
  render for profile save/delete/rename/copy/export and udev/AutoEQ actions.
- **Diagnostics + log modal**: in-process diagnostic events are recorded
  for startup, draft, profile and device/permission/AutoEQ actions with
  severity filtering, search, copy-report, clear, counts and an open-log
  modal reachable from Settings > Diagnostics. Errors still duplicate to
  stderr.
- **Add-curve modal (offline)**: Curves' add actions and Tuning's Add
  measurement open the 640 px AddTraceModal layout with disabled search,
  download-database prompt (reports unavailable offline instead of
  pretending), Import file row and validation errors. Imported measurement/
  target files parse through `glacier-core::autoeq::parse_curve_text`,
  update trace lists/selects, toasts and graph immediately. Online database
  download/search and cached owner/database management remain pending.
- **Draft recovery**: dirty editor states are written to
  `editor-draft.json` in the app data dir (atomic replace, removed when clean),
  loaded/validated at startup, and guarded while recovery is pending. The
  header shows the Editing paused chip with popover restore/discard actions;
  restoring normalizes through DESKTOP_DAC_CAPS, prefills the profile name,
  pushes undo, and toasts; discarding clears the stored draft. Saving a
  profile clears the draft. Invalid drafts show the unreadable state and
  error toast. Editing shortcuts and core mutations are blocked while
  recovery is pending.
- **Profile import preview modal**: file imports validate .txt and parse
  through glacier-core; clipboard Paste and Import now open the import
  preview dialog instead of silently applying. The dialog has Save profile /
  Editor only mode toggle, profile-name input with reserved/overwrite
  warnings, overwrite-existing profile Select, active-filter summary list,
  parse warnings list, Apply/Save + Cancel actions, overwrite confirmation,
  undo snapshot, editor normalization, profile save/reload and localized
  toasts. Import errors and unsupported extension surface as error toasts.
- **Graph legend + applied measurement curves**: visible measurements now draw
  both raw (1.2 px, 44% opacity) and EQ-applied traces, with a desktop graph
  legend for active targets, measurement applied/raw entries, and the EQ curve
  fallback. The legend appears whenever a target or measurement is active.
- **Tuning result feedback**: AutoEQ stores clamp warnings and failures,
  rendered below the Generate control with review heading and bullet list;
  failures also toast and log to diagnostics.
- **Simulated DAC (dev-build preview device, ported from devDevice.ts)**:
  - Pure simulation model `src/sim_device.rs` ports the default Glacier Dummy
    DAC (0x3302:0x43E6, Desktop caps, Walkplay controls), default PEQ pattern,
    capture presets/banks, reconnect semantics, capability normalization,
    all simulated command state (utility filter/amp/gain/balance/mic,
    JA11 controls, Dawn Pro filter/gain/LED/volume codes, Melody preset/name/
    banks, Cayin EQ mode/volume/work/output/gain/balance/filter/brightness/
    auto-off/theme/UAC), reset EQ/controls/factory reset and path helpers.
  - Catalog previews are built from grouped SUPPORTED_DEVICES profiles with
    the original preview path format; preview choices use localized labels.
    Debug builds seed the default dummy record so Device offline shows the
    preview card and dummy summary title just like DEV.
  - Connect simulated DAC, Device chooser modal (scan/connect/DEV badge/browse
    link/help), disconnect, summary card actions and badges, connected header
    status/toolbar (Simulation, Read from DAC, Write to DAC, Disconnect),
    Settings config-header Disconnect, section navigation, protocol preview
    select, connected Overview spec list (chip/outputs/decoding/firmware/USB
    identity), Maintenance confirmations and Controls for Walkplay, Dawn Pro,
    JA11, Melody and Cayin are wired.
  - Read pulls the simulator PEQ through the native path-prompt/profile match
    and replaces dirty edits only after confirmation; Write confirms and
    commits normalized simulated PEQ; reconnect keeps saved presets and
    resets JA11-only connection state; disconnect restores desktop caps.
  - Editor capability ranges now follow the active device (band gain, Q
    mapping, preamp range, filter types) with slider recreation, active-cap
    normalization for pulls/writes/profile loads/resets/AutoEQ and correct
    zero-mark positions. Fixes prior bugs where numeric edits left frequency/Q
    sliders at raw values.
  - Profiles connected mode adds Save-to-DAC row action and simulated DAC
    maintenance resets. Filter response is a collapsible impulse/roll-off
    canvas approximation.
- Real HID transport (`src-gpui/src/hardware.rs`) uses `hidapi` and
  `glacier-core::DeviceSession`: device discovery, probe/connect, Read/Write
  (including Melody user-bank selection and `skip_push_verification`),
  firmware/utility reads and controls, EQ/controls/factory resets, and
  permission retry. I/O is serialized with a process-wide HID lock and runs
  on GPUI background tasks; operations check device identity, surface
  warnings, classify disconnections, and update UI state on completion.
- Post-review hardening (Claude Opus 5.5 read-only audit):
  - Save-profile-to-DAC uses the normal load (with dirty confirm) and write
    confirmation path instead of a pseudo-simulator write; header status is
    updated through the shared commit path.
  - Real hardware slider controls write on Release, never per drag tick;
    all hardware/udev/polkit work is off the UI thread; Read/Write are
    disabled while an operation is pending.
  - Connect honors `hardware_eq` and `auto_pull_on_connect`; pull/read and
    push warnings are surfaced; Melody/JA11 restart rules and Cayin reset
    controls follow core; scans rebuild the real device list and detect
    reused paths; permission errors retry briefly and link to the udev guide.
  - Corrupt settings are backed up as `settings.json.bak.*` before defaults
    can overwrite them; trace IDs are monotonic; AutoEQ runs on a background
    task with active-device caps, input-change cancellation and dirty-edit
    confirmation; graph curves use device sample rate and response model.
  - Undo/redo ignores focused text inputs and open overlays; history clamps
    the active band; language switches rebuild supported filter choices and
    placeholders; plural fallback uses English rules; draft restore follows
    active capabilities; drafts are not rewritten per drag frame; modals fit
    the minimum window; window controls are keyboard-accessible buttons with
    localized labels; rename/import/diagnostics inputs receive focus; Enter
    confirms dialogs.
- Parity completion pass:
  - Melody DAC banks: Profiles "On this DAC" section, per-slot open/switch,
    save-current-EQ-to-bank with bank confirmation, rename dialog (validated
    1-8 alnum, verification readback), refresh names, experimental live
    preview toggle, and multi-slot bank chooser dialog for header writes with
    Melody name loading/retry. Native HID paths use `melody_name`,
    `set_melody_name`, `melody_preset`, and `set_user_eq_bank` / bank reads.
  - Real controls: unified Dawn Pro, JA11, Melody and Cayin panels run on
    both simulated previews and real HID devices. Dawn state/filter/gain/LED/
    volume with optimistic updates and readback refresh; JA11 read retries,
    volume release + hearing-safety confirmation, unverified/unknown outcome
    reporting; Cayin not-loaded field states, refresh, volume/output/UAC
    confirmations, readback verification, write-only work mode, UAC disconnect
    handling; Walkplay real utility panel retry when utility load fails.
  - DAC filter visual: exact `dacFilterModes.ts` time/frequency curve math,
    metadata/labels, grid ticks, impulse/roll-off toggle, hover cursor and
    value readout, area fill and midpoint marker (static target curve matches
    reduced-motion behavior; the 160 ms ease transition is not animated).
  - Online Add-curve modal: native download/validation/cache to
    `online-curves.json`, progress, clear-cache confirmation, ranked search
    index (quality/agreement + model grouping), owner filter, fuzzy search,
    Add measurement with 1 kHz normalization, load errors and offline cache UI.
  - Update flow: native GitHub `latest.json` check, launch check + toast,
    download with progress, minisign signature verification against the
    Tauri public key, AppImage/NSIS install and restart, confirm dialog, and
    unsupported-build reasons. Packaging scripts for AppImage and NSIS live in
    `src-gpui/packaging/` and set the update kind at compile time.
  - Shell: compact `<850px` layout with bottom tab bar, stacked Profiles and
    Tuning pages, compact Device section nav, floating graph preview during
    compact edits (with auto-dismiss/click-dismiss), window minimum size
    matching Tauri (720×500). `show_graph` now hides EQ/Tuning/Profile graphs.
  - Accessibility/shell polish: gpui-base focus traps on every modal (confirm,
    trace, profile import/rename, device chooser, diagnostics, draft popover,
    bank chooser, Melody rename) preserving initial input focus and returning
    to root on close; hover-clear for DAC filter; global shortcuts include
    Ctrl/Cmd+R read and Ctrl/Cmd+Enter write; udev install rescans devices.
  - Additional tests: DAC filter curves, online database parsing/ranking/
    search/normalization, updater feed/version logic, simulated live apply and
    Melody bank/name/reset behavior (36 unit tests total).
- Remaining known gaps: real hardware testing of Melody/Cayin/Dawn Pro/JA11
  control panels (EPZ TP35 Pro verified for connect/read/write/Walkplay
  controls); Linux privileged HID helper fallback when no udev rule is
  installed (the app retries and links to rule installation); exact 160 ms
  filter-curve easing animation; Windows runtime verification (cross-check
  blocked by missing `windres`/MinGW toolchain on this host; Windows
  `send_output_report` path fixed in code); root CI workflow integration
  (packaging scripts and CI checklist documented under `src-gpui/packaging/`);
  DeviceChooser radio/double-click polish; extraction/reuse of Tauri-free
  settings and device-normalization helpers.
- Known compile/runtime gate: `cargo fmt --check`, `cargo clippy --all-targets
  --locked -- -D warnings` and `cargo test --locked` (36 tests) are clean at
  this checkpoint. Driver smoke tests cover settings/language/theme, profiles
  and Melody bank switching/rename/save-to-bank, online database download +
  search + add, live update check, compact shell/floating preview, modal focus
  traps, and simulated/real DAC flows. EPZ TP35 Pro real hardware was verified
  in this pass for async connect/read/write and Walkplay utility controls.

### Phase 1 — backend extraction and one hardware-backed vertical slice

- Extract `src-tauri`'s Tauri-free logic into a service crate (device state,
  HID transport, profiles/settings, diagnostics); keep `src-tauri` as a thin
  adapter so Android and the old desktop build continue to work.
- Promote `src-gpui` into the root workspace and add the GPUI Linux build
  dependencies to the `verify`/release CI jobs and CONTRIBUTING setup notes.
- GPUI app: device list / connect, read EQ, write EQ, profile load/save, using
  direct service calls and background tasks (no Tauri IPC).
- Exit: with a real or simulated DAC, GPUI connects, reads, edits, writes and
  reconnects with the same behavior as the Tauri desktop app; profile and
  settings files round-trip unchanged.

### Phase 2 — editor parity (in progress)

- Done: band add/remove, filter type change, Q/frequency/gain entry,
  preamp, measure endpoints, undo/redo history, ISO snapping, wheel/Shift
  graph controls, empty state, collapse behavior, shared locale catalog
  loading (runtime language only via env/system; picker pending).
- Remaining: trace drawing/graph modes, draft recovery, app keyboard
  shortcuts, unit/precision settings and accessibility pass, language switch
  UI, themes from shared source, CJK/Thai shaping verification.
- Theme: map all built-in CSS themes to GPUI Kit theme JSON from a shared
  source, including light/dark and system appearance.
- Exit: editor parity checklist signed off; full keyboard pass; screen-reader
  smoke test; non-English smoke test.

### Phase 3 — shell parity

- Device pages (overview/controls/maintenance, Cayin / Walkplay / Dawn Pro /
  JA11 / Melody panels), profiles page, traces, tuning/AutoEQ, diagnostics,
  settings, udev guide, update UI.
- Exit: every desktop feature in the current React app has a GPUI counterpart;
  no Tauri commands remain on the GPUI path; no dead-end navigation.

### Phase 4 — packaging, updater, CI and beta

- Linux AppImage (plus existing package formats), Windows NSIS; packaging
  scripts independent of Tauri. Check AppImage library exclusions.
- Updater: same feed/signature story, in-app update UI, restart flow; test
  Tauri→GPUI install/update on both OSes (or document one manual upgrade step
  and keep local data).
- Single instance, window position/size persistence, Windows Snap Layouts,
  file dialogs, clipboard, udev elevation, crash/diagnostics logs.
- CI: GPUI desktop build on Linux and Windows (Windows runner or cached D3D
  shaders for cargo-xwin); keep Android Tauri build and web build working.
- Ship as opt-in beta beside the Tauri desktop app.

### Phase 5 — cutover and cleanup

- Make GPUI the desktop release; keep web + Android on React/Tauri.
- Remove desktop-only code paths from the React app only after coverage
  proves they are unused; keep shared domain/TS code for web/Android.
- Update CONTRIBUTING, release workflow and verification instructions; remove
  desktop Tauri plugins/capabilities that are no longer needed.

## Verification gates (repeat per phase)

1. `cargo fmt --manifest-path src-gpui/Cargo.toml -- --check` and
   `cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets -- -D warnings`
   (after phase 1 promotion: `-p glacier-eq-gpui` in the root workspace).
2. `cargo test --manifest-path src-gpui/Cargo.toml` (pure logic), plus existing
   workspace tests.
3. Linux Wayland + X11 launch, keyboard tab order, no idle wakeups/polling.
4. Windows build/run (VM or runner); text rendering, title bar buttons,
   window controls; Snap Layouts when implemented.
5. Existing `npm run verify` and `npm run verify:rust` still pass.
6. Performance note: startup time, idle CPU and RSS vs Tauri desktop build.
