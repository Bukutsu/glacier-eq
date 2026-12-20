# Maintainer: Bukutsu <bukutsu@users.noreply.github.com>
# Source: https://github.com/Bukutsu/glacier-eq

pkgname=glacier-eq-git
# VCS package: the version comes from the checkout at parse time. A pkgver()
# function would make makepkg rewrite this tracked file on every build.
pkgver=$(
  cd "$_origin"
  { git describe --long --abbrev=7 2>/dev/null ||
    printf 'r%s-g%s' "$(git rev-list --count HEAD)" "$(git rev-parse --short=7 HEAD)"
  } | sed 's/\([^-]*-g\)/r\1/;s/-/./g'
)
pkgrel=1
pkgdesc="Cross-platform parametric EQ editor for USB DACs. Runs offline and works directly with the hardware, on desktop and Android."
arch=('x86_64' 'aarch64')
url="https://github.com/Bukutsu/glacier-eq"
license=('GPL-3.0-only')
depends=(
  'polkit'
  'wayland'
  'libxkbcommon'
  'fontconfig'
  'systemd-libs'
  'hicolor-icon-theme'
  'desktop-file-utils'
)
makedepends=(
  'base-devel'
  'cargo'
  'git'
  'pkgconf'
  'rust'
)
# makepkg's -flto turns the C objects of ring (pulled in by the updater's TLS)
# into LTO bitcode that rust-lld cannot link.
options=('!lto')
install=glacier-eq.install
provides=('glacier-eq')
conflicts=('glacier-eq')

# Build from local checkout instead of re-cloning.
# Keeps the README flow (clone, cd, makepkg -si) lean.
source=()
sha256sums=()

case "$startdir" in
  "") _origin="$PWD" ;;
  *) _origin="$startdir" ;;
esac

build() {
  cd "$_origin"
  cargo build --release --locked --manifest-path src-gpui/Cargo.toml
  cargo build --release --locked -p glacier-core --bin glacier-eq-cli
}

package() {
  cd "$_origin"

  # Binaries
  install -Dm755 "src-gpui/target/release/glacier-eq-gpui" "${pkgdir}/usr/bin/glacier-eq-gpui"
  install -Dm755 "target/release/glacier-eq-cli" "${pkgdir}/usr/bin/glacier-eq-cli"

  # Desktop file
  install -Dm644 "src-gpui/packaging/com.bukutsu.glaciereq.desktop" "${pkgdir}/usr/share/applications/com.bukutsu.glaciereq.desktop"

  # License
  install -Dm644 "LICENSE" "${pkgdir}/usr/share/licenses/${pkgname}/LICENSE"

  # Icon
  install -Dm644 "src-gpui/packaging/icons/com.bukutsu.glaciereq.png" "${pkgdir}/usr/share/icons/hicolor/128x128/apps/com.bukutsu.glaciereq.png"

  # Udev rules
  install -Dm644 "udev/69-glacier-eq.rules" "${pkgdir}/usr/lib/udev/rules.d/69-glacier-eq.rules"
}
