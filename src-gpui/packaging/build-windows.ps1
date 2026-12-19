# Build the GPUI desktop binary and an NSIS installer for Windows.
# Requires: Rust toolchain and NSIS (makensis) on PATH.
param(
  [string]$Version = "0.20.0"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path))
$crate = Join-Path $root "src-gpui"
$env:GLACIER_EQ_UPDATE_KIND = "nsis"
cargo build --manifest-path (Join-Path $crate "Cargo.toml") --release --locked
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
$makensis = Get-Command makensis -ErrorAction SilentlyContinue
if (-not $makensis) {
  throw "makensis is required to build the installer (install NSIS)"
}
Push-Location $crate
try {
  & $makensis.Source "/DAPP_VERSION=$Version" (Join-Path $crate "packaging\installer.nsi")
  if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
} finally {
  Pop-Location
}
Write-Host "Built $crate\Glacier-EQ-$Version-x64-setup.exe"
