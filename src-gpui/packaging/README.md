# GPUI desktop packaging

These scripts build standalone desktop artifacts for the `src-gpui` spike
without touching the root Tauri workspace.

## Linux AppImage

Requirements: Rust toolchain, `cpio`, `gzip`, and `linuxdeploy` or
`appimagetool` on `PATH`.

```sh
VERSION=0.20.0 src-gpui/packaging/build-linux-appimage.sh
```

The script sets `GLACIER_EQ_UPDATE_KIND=appimage` at compile time so the
in-app updater downloads, verifies (minisign) and swaps the running AppImage.
At runtime an AppImage launched normally also sets `APPIMAGE` and is detected
as self-updatable.

## Windows NSIS

Requirements: Rust toolchain and NSIS (`makensis`) on `PATH`.

```powershell
pwsh src-gpui/packaging/build-windows.ps1 -Version 0.20.0
```

The script sets `GLACIER_EQ_UPDATE_KIND=nsis` at compile time. The in-app
updater downloads and verifies the installer with the same minisign public key
as `src-tauri/tauri.conf.json`, then launches it silently (`/S`).

## CI

When promoting `src-gpui` into the root workspace, add jobs for:

1. `cargo fmt --manifest-path src-gpui/Cargo.toml -- --check`
2. `cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets --locked -- -D warnings`
3. `cargo test --manifest-path src-gpui/Cargo.toml --locked`
4. Linux build + the AppImage script above.
5. Windows `cargo check --target x86_64-pc-windows-gnu` (or a Windows runner)
   and `build-windows.ps1`.
6. The existing `npm run verify` and `npm run verify:rust` jobs.
