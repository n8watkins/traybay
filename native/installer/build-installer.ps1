<#
.SYNOPSIS
  Builds Traybay_<version>_x64-setup.exe with NSIS from the native shell's release exe.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File native\installer\build-installer.ps1 `
    -Exe native\target\release\traybay.exe -Out native\target\installer

.EXAMPLE
  # A test installer that uses another name everywhere (folder, shortcut, Installed-apps key,
  # AppUserModelID), so it never touches a real Traybay install, and has the test switches
  # (TRAYBAY_TEST_SETUP_KEEPS_APP):
  ... -TestName "Traybay CI" -Version 9.9.9 -Exe <any exe>

  -Makensis  path to makensis.exe (default: one on PATH, NSIS's own folder, or the one Tauri downloaded)
  -Version   semver x.y.z, with a prerelease or build part such as 0.7.0-rc.1 (default: the root workspace version in Cargo.toml)
  -Icon      the icon file (default: the Tauri app's, which installs before the rename used too)
#>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$TestName = "",
    [string]$Version = "",
    [string]$Icon = "",
    [string]$Makensis = ""
)
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not (Test-Path -LiteralPath $Exe)) { throw "exe not found: $Exe" }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path

if (-not $Makensis) {
    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($cmd) { $Makensis = $cmd.Source }
}
if (-not $Makensis) {
    $candidates = @(
        "C:\Program Files (x86)\NSIS\makensis.exe",
        "C:\Program Files\NSIS\makensis.exe",
        (Join-Path $env:LOCALAPPDATA "tauri\NSIS\makensis.exe")
    )
    $Makensis = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $Makensis -or -not (Test-Path -LiteralPath $Makensis)) { throw "makensis.exe not found; pass -Makensis" }

if (-not $Version) {
    $toml = Get-Content -LiteralPath (Join-Path $repo "Cargo.toml") -Raw
    if ($toml -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)"') { throw "workspace version not found in Cargo.toml" }
    $Version = $Matches[1]
}
if ($Version -notmatch '^(\d+\.\d+\.\d+)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$') { throw "version must be semver (x.y.z, optionally -prerelease and +build), got '$Version'" }
# The installer's own file version has four numbers: the numeric core and 0 (as native/build.rs).
$version4 = "$($Matches[1]).0"
# What Tauri's template adds to the installed size: the exe's size in kB.
$sizeKb = [int][math]::Floor((Get-Item -LiteralPath $Exe).Length / 1024)
if (-not $Icon) { $Icon = Join-Path $repo "app\src-tauri\icons\icon.ico" }
if (-not (Test-Path -LiteralPath $Icon)) { throw "icon not found: $Icon" }

$name = "Traybay"
$bundleId = "dev.n8builds.traybay"
$outName = "Traybay_${Version}_x64-setup.exe"
# The install it replaces: the real one's old name (traybay.nsi's defaults), or for a test build
# a test name, so a test install never removes a real one.
$oldArgs = @()
if ($TestName) {
    $name = $TestName
    $bundleId = "test." + ($TestName -replace '[^A-Za-z0-9]', '').ToLowerInvariant()
    $outName = ($TestName -replace '[^A-Za-z0-9]', '') + "_${Version}_x64-setup.exe"
    $oldArgs = @("/DOLD_PRODUCT_NAME=$TestName Old", "/DOLD_BUNDLE_ID=$bundleId.old")
}
$outFile = Join-Path $Out $outName
if (Test-Path -LiteralPath $outFile) { Remove-Item -LiteralPath $outFile }

$nsisArgs = @(
    "/V2",
    "/DPRODUCT_NAME=$name",
    "/DBUNDLE_ID=$bundleId",
    "/DVERSION=$Version",
    "/DVERSION_4=$version4",
    "/DESTIMATEDSIZE=$sizeKb",
    "/DEXE_SRC=$Exe",
    "/DICON_FILE=$Icon",
    "/DOUT_FILE=$outFile"
) + $oldArgs + @((Join-Path $PSScriptRoot "traybay.nsi"))
# Test installers only: the switches CI uses to reach failure paths (traybay.nsi, TEST_HOOKS).
if ($TestName) { $nsisArgs = @("/DTEST_HOOKS") + $nsisArgs }
& $Makensis @nsisArgs
if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }

Write-Output "built $outFile ($((Get-Item -LiteralPath $outFile).Length) bytes)"
