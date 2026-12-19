# GPUI desktop packaging

These scripts build standalone desktop artifacts for the `src-gpui` spike
without touching the root Tauri workspace.

## Linux AppImage

Requirements: Rust toolchain and `linuxdeploy` or `appimagetool` on `PATH`.

```sh
src-gpui/packaging/build-linux-appimage.sh
```

The script sets `GLACIER_EQ_UPDATE_KIND=appimage` at compile time so the
in-app updater downloads, verifies (minisign) and swaps the running AppImage.
At runtime the updater additionally requires `APPIMAGE`/`APPDIR` to belong to
the running process; debug builds and unmarked release builds are unsupported.

## Windows NSIS

Requirements: Rust toolchain and NSIS (`makensis`) on `PATH`.

```powershell
pwsh src-gpui/packaging/build-windows.ps1
```

The script sets `GLACIER_EQ_UPDATE_KIND=nsis` only for the cargo build and
restores the environment afterwards. The in-app updater reads the GPUI-specific
release feed `latest-gpui.json` with platform keys
`linux-x86_64-gpui-appimage` and `windows-x86_64-gpui-nsis`, verifies downloads
with the same minisign key as `src-tauri/tauri.conf.json`, then installs and
restarts. Publish that feed alongside the Tauri release feed when packaging
GPUI artifacts (`node src-gpui/scripts/make_gpui_update_manifest.mjs <assets-dir>
<version> <tag> <owner/repo> [notes-file]` writes `latest-gpui.json` into the
assets directory).

## CI

When promoting `src-gpui` into the root workspace, add jobs for:

1. `cargo fmt --manifest-path src-gpui/Cargo.toml -- --check`
2. `cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets --locked -- -D warnings`
3. `cargo test --manifest-path src-gpui/Cargo.toml --locked`
4. Linux build + the AppImage script above.
5. Windows `cargo check --target x86_64-pc-windows-gnu` (or a Windows runner)
   and `build-windows.ps1`.
6. The existing `npm run verify` and `npm run verify:rust` jobs.
