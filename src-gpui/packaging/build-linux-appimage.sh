#!/usr/bin/env bash
# Build a signed-update-ready Linux AppImage for the GPUI desktop spike.
# Requires: cargo and linuxdeploy (or appimagetool) on PATH.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
crate="$root/src-gpui"
dist="$crate/dist"
appdir="$crate/target/appimage/GlacierEQ.AppDir"

command -v cargo >/dev/null || { echo "cargo is required" >&2; exit 1; }
if ! command -v linuxdeploy >/dev/null && ! command -v appimagetool >/dev/null; then
  echo "linuxdeploy or appimagetool is required (https://github.com/linuxdeploy/linuxdeploy/releases)" >&2
  exit 1
fi

# Compile the update support marker into the binary so the updater treats
# AppImage installs as self-updatable.
GLACIER_EQ_UPDATE_KIND=appimage RUSTFLAGS="-C link-arg=-Wl,-z,pack-relative-relocs" cargo build --manifest-path "$crate/Cargo.toml" --release --locked

rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/128x128/apps" "$appdir/usr/share/metainfo" "$dist"
install -m 0755 "$crate/target/release/glacier-eq-gpui" "$appdir/usr/bin/glacier-eq-gpui"
install -m 0644 "$crate/packaging/com.bukutsu.glaciereq.desktop" "$appdir/usr/share/applications/com.bukutsu.glaciereq.desktop"
install -m 0644 "$crate/packaging/icons/com.bukutsu.glaciereq.png" "$appdir/usr/share/icons/hicolor/128x128/apps/com.bukutsu.glaciereq.png"
install -m 0755 "$crate/packaging/AppRun" "$appdir/AppRun"
install -m 0644 "$crate/packaging/com.bukutsu.glaciereq.metainfo.xml" "$appdir/usr/share/metainfo/com.bukutsu.glaciereq.appdata.xml"
ln -sf usr/share/icons/hicolor/128x128/apps/com.bukutsu.glaciereq.png "$appdir/com.bukutsu.glaciereq.png"
ln -sf usr/share/icons/hicolor/128x128/apps/com.bukutsu.glaciereq.png "$appdir/.DirIcon"
ln -sf usr/share/applications/com.bukutsu.glaciereq.desktop "$appdir/com.bukutsu.glaciereq.desktop"

cargo_version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$crate/Cargo.toml" | head -n1)"
if [ -n "${VERSION:-}" ] && [ "$VERSION" != "$cargo_version" ]; then
  echo "VERSION=$VERSION does not match src-gpui/Cargo.toml version $cargo_version; bump Cargo.toml instead" >&2
  exit 1
fi
# AppImage update metadata (gh-releases-zsync): lets Gear Lever / Shelly
# check for updates against the release .zsync asset, same URL shape the
# Tauri builds used. Override with GLACIER_EQ_APPIMAGE_UPDATE_INFO.
repo_full="${GITHUB_REPOSITORY:-Bukutsu/glacier-eq}"
update_info="${GLACIER_EQ_APPIMAGE_UPDATE_INFO:-gh-releases-zsync|${repo_full%%/*}|${repo_full##*/}|latest|Glacier-EQ-*-x86_64.AppImage.zsync}"

out="$dist/Glacier-EQ-$cargo_version-x86_64.AppImage"
if command -v linuxdeploy >/dev/null; then
  pushd "$crate/target/appimage" >/dev/null
  LDAI_UPDATE_INFORMATION="$update_info" linuxdeploy --appdir "$appdir" --output appimage
  built="$(find "$crate/target/appimage" -maxdepth 1 -name '*.AppImage' | head -n1 || true)"
  popd >/dev/null
  [ -n "$built" ] || { echo "linuxdeploy did not produce an AppImage" >&2; exit 1; }
  mv -f "$built" "$out"
else
  appimagetool -u "$update_info" "$appdir" "$out"
fi
echo "Built $out"
