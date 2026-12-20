# Build the GPUI desktop binary and an NSIS installer for Windows.
# Requires: Rust toolchain and NSIS (makensis) on PATH.
param(
  [string]$Version = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path))
$crate = Join-Path $root "src-gpui"
$cargoToml = Get-Content (Join-Path $crate "Cargo.toml")
$cargoVersion = (($cargoToml | Select-String '^version = "([^"]+)"').Matches[0].Groups[1].Value)
if (-not $Version) { $Version = $cargoVersion }
if ($Version -ne $cargoVersion) {
  throw "Version $Version does not match src-gpui/Cargo.toml version $cargoVersion; bump Cargo.toml instead"
}
$previousKind = $env:GLACIER_EQ_UPDATE_KIND
try {
  $env:GLACIER_EQ_UPDATE_KIND = "nsis"
  cargo build --manifest-path (Join-Path $crate "Cargo.toml") --release --locked
  if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
  if ($null -eq $previousKind) {
    Remove-Item Env:GLACIER_EQ_UPDATE_KIND -ErrorAction SilentlyContinue
  } else {
    $env:GLACIER_EQ_UPDATE_KIND = $previousKind
  }
}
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
