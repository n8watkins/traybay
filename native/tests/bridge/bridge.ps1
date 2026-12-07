# The rename on a Windows runner (CI's "Bridge" jobs; docs/NATIVE-SWITCH.md,
# section 5, and docs/DECISIONS.md, D49): an install of N8 Tray 0.7.0 (R0,
# the native shell built from the switch's merge commit, still named N8 Tray
# and on contract 2) updates itself through its own updater to Traybay (R1,
# this commit), from a feed served on this runner over plain HTTP. Both builds
# trust one throwaway updater key (the test-updates feature).
#
#   0. R0 is installed as a user has it (/S): %LOCALAPPDATA%\N8 Tray, its
#      Installed-apps entry and shortcuts.
#   1. Its data folder holds settings (keys of every kind, one no build knows),
#      a day of history with the host's own rows, and two contract 2 apps
#      (traybay-fake-module-v2): "fake2" installed outside the folder, and
#      "moved" installed by the host in its `apps` folder (%N8TRAY_APPS%), with
#      start at sign-in off for it, so only the move's own restart starts it
#      again. R0 starts and hosts both.
#   2. R0 is started with --install-update (what Install in its window runs):
#      it installs R1's setup, which puts Traybay in Programs\Traybay, removes
#      N8 Tray's install and starts Traybay, whose first start moves the data.
#      With -Crash <copy|move|done> that first start ends the process after
#      the move's step (TRAYBAY_TEST_MIGRATION_CRASH, test builds only), and the
#      next start, without it, finishes the move.
#   3. Then: one traybay.exe runs from Programs\Traybay at R1's version; one
#      Installed-apps entry, Traybay's, and N8 Tray's entry, publisher key,
#      shortcuts and install folder are gone; Traybay's Start menu shortcut
#      has the AppUserModelID dev.n8builds.traybay (and a desktop shortcut when
#      N8 Tray had one); migration.json says done; every settings key is kept;
#      the history's host rows take Traybay's id and N8 Tray's log is carried
#      over; "fake2" kept its process and is hosted through the bridge (the old
#      lease, N8Tray\run\host.json, is Traybay's and lists it); "moved" runs
#      from Traybay\apps, started again by the move, and is hosted the same
#      way; a contract 3 app (traybay-fake-module) dropped into
#      Traybay\modules is hosted natively (the new lease lists it, the old one
#      does not).
#   H. With -HeldTools a program the host does not know (a copy of the fake
#      module started by hand, in no manifest) runs from N8 Tray's `tools`
#      folder through the update. Traybay may not stop it (D12), so its first
#      start stops nothing: after the wait for apps to be recognized, Details
#      names the program, migration.json stays at move, "moved" keeps its
#      process in the old `apps`, and both old folders stay. Once the program
#      is gone, the next start moves both folders and the checks of 3 follow.
#   4. An old copy (R0's exe, kept from before the update) started while
#      Traybay runs finds the old host lock held and exits; started while
#      Traybay is not running, it hosts the contract 2 apps, and the next
#      Traybay start asks it to exit and hosts them again.
#
# In a test home (the default) every copy runs in folders of this run: R0 in
# N8TRAY_HOME, Traybay in TRAYBAY_HOME with TRAYBAY_BRIDGE_HOME naming R0's,
# and the user's real folders are checked to stay untouched. With -RealHome
# both use the user's real folders (%LOCALAPPDATA%\N8Tray, then
# %LOCALAPPDATA%\Traybay), as on a user's PC, and only the feed is the
# runner's; then also:
#
#   R1. The sign-in value "N8 Tray" (R0's, written as R0 writes it) is gone and
#       "Traybay" is written for Programs\Traybay\traybay.exe, as the setting
#       says; turned off and on in Traybay's window, it follows.
#   R2. The Tauri app's WebView folders (com.n8watkins.n8tray, held open while
#       R0 runs so R0 cannot delete it, and com.n8watkins.n8tray.measure) are
#       gone and the log says so.
#   R3. The old copy started while Traybay was not running may write its own
#       "N8 Tray" value; the next Traybay start removes it again.
#
# With -R0Kind tauri the old install is the Tauri app 0.6.0 (built from its
# tag), the release every 0.6.x install still runs: it updates through its
# own updater, Install in its window's banner (WebDriver, -NativeDriver), from
# a feed named latest.json, the stepping stone, straight to R1, and the same
# checks follow (its window makes the WebView folder itself). Step 4 is the
# native R0's and is not run.
#
# Installs the real product names: CI runners only (CI=true and
# GITHUB_ACTIONS). Never on a PC someone is using.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File native\tests\bridge\bridge.ps1 `
#     -R0Setup <N8 Tray 0.7.0 setup> -R0Version 0.7.0 -R1Setup <Traybay setup> -R1Version 0.8.0 `
#     -FakeV2 <traybay-fake-module-v2.exe> -FakeV3 <traybay-fake-module.exe> -Out bridge
#   powershell ... bridge.ps1 -RealHome [-Crash copy|move|done] ... -Out bridge-real
#   powershell ... bridge.ps1 -HeldTools ... -Out bridge-held
#   (R1's signature is the file next to it, <setup>.sig)
param(
  [Parameter(Mandatory)] [string]$R0Setup,
  [Parameter(Mandatory)] [string]$R0Version,
  [Parameter(Mandatory)] [string]$R1Setup,
  [Parameter(Mandatory)] [string]$R1Version,
  [Parameter(Mandatory)] [string]$FakeV2,
  [Parameter(Mandatory)] [string]$FakeV3,
  # "tauri": the old install is the Tauri app 0.6.0 instead of R0 (see below).
  [ValidateSet("native", "tauri")] [string]$R0Kind = "native",
  [string]$NativeDriver = "",
  [switch]$RealHome,
  [ValidateSet("", "none", "copy", "move", "done")] [string]$Crash = "",
  # A program Traybay does not know runs from the old tools folder (step H).
  [switch]$HeldTools,
  [string]$Out = "bridge",
  [string]$Work = (Join-Path $env:RUNNER_TEMP "bridge-run"),
  [int]$Port = 8766
)
$ErrorActionPreference = "Stop"
if ($Crash -eq "none") { $Crash = "" }
$tauri = $R0Kind -eq "tauri"
if ($tauri -and -not $NativeDriver) { throw "-R0Kind tauri needs -NativeDriver (msedgedriver for the Tauri window)" }
if ($tauri -and $Crash) { throw "the crash runs are R0's" }
if ($HeldTools -and ($tauri -or $Crash)) { throw "-HeldTools runs from R0, without -Crash" }
if ($env:CI -ne "true" -or -not $env:GITHUB_ACTIONS -or $env:RUNNER_ENVIRONMENT -ne "github-hosted") { throw "This test installs N8 Tray and Traybay under their real names: GitHub-hosted runners only (CI=true, GITHUB_ACTIONS, RUNNER_ENVIRONMENT=github-hosted)." }

# Every variable either build reads; one set for the user or the machine would
# make this run another one.
$testVars = @(
  "N8TRAY_HOME", "N8TRAY_RUN_DIR", "N8TRAY_MODULES_DIR", "N8TRAY_UPDATE_FEED",
  "TRAYBAY_HOME", "TRAYBAY_RUN_DIR", "TRAYBAY_MODULES_DIR", "TRAYBAY_UPDATE_FEED", "TRAYBAY_BRIDGE_HOME", "TRAYBAY_TEST_MIGRATION_CRASH"
)
foreach ($name in $testVars) {
  if ([Environment]::GetEnvironmentVariable($name, "User") -or [Environment]::GetEnvironmentVariable($name, "Machine")) { throw "$name is set for the user or the machine: this test needs a fresh runner." }
  Remove-Item "env:$name" -ErrorAction SilentlyContinue
}

$programs = [Environment]::GetFolderPath("Programs")
$desktop = [Environment]::GetFolderPath("DesktopDirectory")
$uninstRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
# N8 Tray, as R0 installs it.
$oldProduct = "N8 Tray"
$oldInstallDir = Join-Path $env:LOCALAPPDATA $oldProduct
$oldExe = Join-Path $oldInstallDir "n8tray.exe"
$oldUninstallKey = "$uninstRoot\$oldProduct"
$oldPublisherKey = "HKCU:\Software\n8builds.dev\$oldProduct"
$oldStartLink = Join-Path $programs "$oldProduct.lnk"
$oldDesktopLink = Join-Path $desktop "$oldProduct.lnk"
# Traybay, as R1 installs it.
$product = "Traybay"
$installDir = Join-Path $env:LOCALAPPDATA "Programs\$product"
$exe = Join-Path $installDir "traybay.exe"
$uninstallKey = "$uninstRoot\$product"
$startLink = Join-Path $programs "$product.lnk"
$desktopLink = Join-Path $desktop "$product.lnk"
$aumid = "dev.n8builds.traybay"
# The user's real data folders, and the Tauri app's WebView folders.
$userOldHome = Join-Path $env:LOCALAPPDATA "N8Tray"
$userNewHome = Join-Path $env:LOCALAPPDATA "Traybay"
$webViewData = Join-Path $env:LOCALAPPDATA "com.n8watkins.n8tray"
$webViewMeasure = Join-Path $env:LOCALAPPDATA "com.n8watkins.n8tray.measure"

foreach ($there in $oldUninstallKey, $uninstallKey, $oldInstallDir, $installDir, $userOldHome, $userNewHome, $webViewData, $webViewMeasure, $oldStartLink, $startLink) {
  if (Test-Path -LiteralPath $there) { throw "$there is already here: this test needs a fresh runner." }
}
foreach ($value in $oldProduct, $product) {
  if (@(Get-Item $runKey -ErrorAction SilentlyContinue | ForEach-Object { $_.GetValueNames() }) -contains $value) { throw "The sign-in value '$value' is already here: this test needs a fresh runner." }
}

New-Item -ItemType Directory -Force $Work, $Out | Out-Null
$Work = (Resolve-Path $Work).Path
$out = (Resolve-Path $Out).Path
$oldHome = if ($RealHome) { $userOldHome } else { Join-Path $Work "old-home" }
$newHome = if ($RealHome) { $userNewHome } else { Join-Path $Work "home" }
$oldRun = Join-Path $oldHome "run"
$newRun = Join-Path $newHome "run"
$feedDir = Join-Path $Work "feed"
$feedUrl = "http://127.0.0.1:$Port/latest.json"
# The apps: "fake2" and "fake3" outside both data folders, "moved" in the old one's `apps`.
$fake2Path = Join-Path $Work "ext\fake2\fakeapp2.exe"
$fake3Path = Join-Path $Work "ext\fake3\fakeapp3.exe"
$movedOldPath = Join-Path $oldHome "apps\moved\fakemoved.exe"
$movedNewPath = Join-Path $newHome "apps\moved\fakemoved.exe"
# -HeldTools: the program in the old `tools` that no manifest names.
$holderOldPath = Join-Path $oldHome "tools\kit\holder.exe"
$holderNewPath = Join-Path $newHome "tools\kit\holder.exe"
# R0's exe, kept before the update replaces it: step 4 starts it again.
$r0Copy = Join-Path $Work "r0\n8tray.exe"
$repo = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$results = [ordered]@{ passed = $false; mode = $(if ($RealHome) { "real home" } else { "test home" }); crash = $(if ($Crash) { $Crash } else { "none" }); heldTools = [bool]$HeldTools; steps = [ordered]@{}; notes = @() }
$server = $null
$script:ownsInstall = $false
$script:setUserEnv = @()
$script:heldOpen = $null
$script:oldCopyProc = $null
$script:holder = $null

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class BridgeWin {
  delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);

  /// The visible top-level windows of a process, topmost first.
  public static IntPtr[] Visible(uint pid) {
    var found = new List<IntPtr>();
    EnumWindows((h, p) => { uint q; GetWindowThreadProcessId(h, out q); if (q == pid && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }

  public static string Title(IntPtr h) { var s = new StringBuilder(4096); GetWindowText(h, s, 4096); return s.ToString(); }
}

public static class LinkAumid {
  [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
  class ShellLink { }

  [StructLayout(LayoutKind.Sequential)]
  struct PropertyKey { public Guid fmtid; public uint pid; }

  [StructLayout(LayoutKind.Sequential)]
  struct PropVariant { public ushort vt; public ushort r1; public ushort r2; public ushort r3; public IntPtr p; public IntPtr p2; }

  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
  interface IPropertyStore {
    int GetCount(out uint count);
    int GetAt(uint i, out PropertyKey key);
    int GetValue(ref PropertyKey key, out PropVariant value);
    int SetValue(ref PropertyKey key, ref PropVariant value);
    int Commit();
  }

  [DllImport("ole32.dll")]
  static extern int PropVariantClear(ref PropVariant pv);

  /// The shortcut's System.AppUserModel.ID, or "" when it has none.
  public static string Read(string path) {
    object link = new ShellLink();
    ((IPersistFile)link).Load(path, 0);
    var store = (IPropertyStore)link;
    var key = new PropertyKey { fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 };
    PropVariant v;
    store.GetValue(ref key, out v);
    string s = (v.vt == 31 || v.vt == 8) && v.p != IntPtr.Zero ? Marshal.PtrToStringUni(v.p) : "";
    PropVariantClear(ref v);
    Marshal.ReleaseComObject(link);
    return s;
  }
}
"@

# ---- small helpers -----------------------------------------------------------

function Note($text) {
  $line = "{0:HH:mm:ss} {1}" -f (Get-Date), $text
  Write-Host $line
  Add-Content (Join-Path $out "bridge.log") $line
}
function Fail($text) { throw "FAILED: $text" }
function Wait-Until([scriptblock]$Condition, [int]$Seconds, [string]$What) {
  $end = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $end) {
    $v = & $Condition
    if ($v) { return $v }
    Start-Sleep -Milliseconds 250
  }
  Fail "$What (waited $Seconds s)"
}
function Read-Json($path) {
  for ($i = 0; $i -lt 8; $i++) {
    try { return (Get-Content -Raw -LiteralPath $path -ErrorAction Stop | ConvertFrom-Json) } catch { Start-Sleep -Milliseconds 150 }
  }
  $null
}
function Write-Utf8($path, $text) {
  New-Item -ItemType Directory -Force (Split-Path -Parent $path) | Out-Null
  [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding $false))
}
function Set-Env($name, $value) {
  Set-Item "env:$name" $value
  [Environment]::SetEnvironmentVariable($name, $value, "User")
  if ($script:setUserEnv -notcontains $name) { $script:setUserEnv += $name }
}
function Clear-Env($name) {
  Remove-Item "env:$name" -ErrorAction SilentlyContinue
  [Environment]::SetEnvironmentVariable($name, $null, "User")
}

# A host's status.json: its version and its apps.
function Status($dir) { Read-Json (Join-Path $dir "status.json") }
function App-Running($id) { $s = Status $newHome; if ($s) { @($s.apps | Where-Object { $_.id -eq $id -and $_.running }).Count -eq 1 } else { $false } }

# A lease as the host wrote it. The heartbeat is read from the text, so
# nothing turns it into a local time on the way.
function Lease($run) {
  $t = $null
  try { $t = [IO.File]::ReadAllText((Join-Path $run "host.json")) } catch { return $null }
  $p = [regex]::Match($t, '"pid"\s*:\s*(\d+)').Groups[1].Value
  $hb = [regex]::Match($t, '"heartbeat"\s*:\s*"([^"]+)"').Groups[1].Value
  $hosting = [regex]::Match($t, '"hosting"\s*:\s*\[([^\]]*)\]').Groups[1].Value
  if (-not $p -or -not $hb) { return $null }
  [pscustomobject]@{
    hostPid   = [int]$p
    contract  = [regex]::Match($t, '"contract"\s*:\s*(\d+)').Groups[1].Value
    host      = [regex]::Match($t, '"host"\s*:\s*"([^"]*)"').Groups[1].Value
    heartbeat = [DateTimeOffset]::Parse($hb, [Globalization.CultureInfo]::InvariantCulture)
    hosting   = @([regex]::Matches($hosting, '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
  }
}
function Fresh-Lease($run, $hostPid, $id) {
  $l = Lease $run
  if ($l -and $l.hostPid -eq $hostPid -and ([DateTimeOffset]::UtcNow - $l.heartbeat).TotalSeconds -lt 15 -and ($l.hosting -contains $id)) { $l }
}

function Processes-Named($name) { @(Get-CimInstance Win32_Process -Filter "Name = '$name'") }
# traybay.exe from Programs\Traybay; every n8tray.exe, wherever it runs from.
function Tray-Copies { @(Processes-Named "traybay.exe" | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($installDir + "\", [StringComparison]::OrdinalIgnoreCase) }) }
function Old-Copies { @(Processes-Named "n8tray.exe") }
function App-Processes($path) { @(Processes-Named (Split-Path -Leaf $path) | Where-Object { $_.ExecutablePath -ieq $path }) }
function Version-Of($key) { (Get-ItemProperty -Path $key -ErrorAction SilentlyContinue).DisplayVersion }

# Every Installed-apps entry whose key or name matches, for this user and the machine.
function Installed-Entries($like) {
  $roots = @(
    "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    "HKCU:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
  )
  @(foreach ($r in $roots) {
    Get-ChildItem $r -ErrorAction SilentlyContinue | ForEach-Object {
      $p = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
      if ($_.PSChildName -like $like -or ($p -and "$($p.DisplayName)" -like $like)) { "$($_.Name) = '$($p.DisplayName)' $($p.DisplayVersion)" }
    }
  })
}

# A sign-in value, kind and value as stored (environment names unexpanded).
function Run-Value($name) {
  $k = Get-Item $runKey -ErrorAction SilentlyContinue
  if (-not $k -or $k.GetValueNames() -notcontains $name) { return $null }
  "$($k.GetValueKind($name))|$($k.GetValue($name, $null, 'DoNotExpandEnvironmentNames'))"
}

function Read-Shortcut([string]$path) {
  if (-not (Test-Path -LiteralPath $path)) { return $null }
  $sh = New-Object -ComObject WScript.Shell
  $l = $sh.CreateShortcut($path)
  [pscustomobject]@{ target = $l.TargetPath; args = $l.Arguments; workdir = $l.WorkingDirectory; aumid = [LinkAumid]::Read($path) }
}

# Settings as path -> JSON text of each value, objects walked, arrays whole.
function Leaves($node, [string]$path, [hashtable]$acc) {
  if ($node -is [System.Management.Automation.PSCustomObject]) {
    $props = @($node.PSObject.Properties)
    if ($props.Count -eq 0) { $acc[$path] = "{}" }
    foreach ($p in $props) { Leaves $p.Value "$path/$($p.Name)" $acc }
  } elseif ($node -is [int] -or $node -is [long] -or $node -is [double] -or $node -is [decimal]) {
    # A number by its value: 3 and 3.0 are one setting.
    $acc[$path] = ([double]$node).ToString("R", [Globalization.CultureInfo]::InvariantCulture)
  } else {
    $acc[$path] = ConvertTo-Json -InputObject $node -Compress -Depth 20
  }
}
function Settings-Leaves($dir) {
  $s = Read-Json (Join-Path $dir "settings.json")
  if (-not $s) { Fail "$dir\settings.json cannot be read" }
  $acc = @{}
  Leaves $s "" $acc
  $acc
}
# The baseline's keys that are missing in $dir now or have another value.
function Settings-Lost([hashtable]$baseline, $dir) {
  $now = Settings-Leaves $dir
  @(foreach ($k in ($baseline.Keys | Sort-Object)) {
    if (-not $now.ContainsKey($k)) { "$k missing (was $($baseline[$k]))" }
    elseif ($now[$k] -cne $baseline[$k]) { "$k is $($now[$k]), was $($baseline[$k])" }
  })
}
function Set-Setting($dir, $path, $value) {
  node (Join-Path $PSScriptRoot "set-json.mjs") (Join-Path $dir "settings.json") $path $value
  if ($LASTEXITCODE -ne 0) { Fail "set-json.mjs $path" }
}

function Log-Text($dir) {
  $logs = Join-Path $dir "logs"
  if (-not (Test-Path $logs)) { return "" }
  (Get-ChildItem $logs -File | Sort-Object LastWriteTime | ForEach-Object { Get-Content -Raw $_.FullName }) -join "`n"
}
function New-Log { Log-Text $newHome }
function Traybay-Starts { ([regex]::Matches((New-Log), "Traybay $([regex]::Escape($R1Version)) started \(native shell")).Count }
function Copy-Logs($name) {
  foreach ($pair in @(@("old", $oldHome), @("new", $newHome))) {
    $from = Join-Path $pair[1] "logs"
    if (Test-Path $from) {
      $dest = Join-Path $out "logs-$name-$($pair[0])"
      New-Item -ItemType Directory -Force $dest | Out-Null
      Copy-Item (Join-Path $from "*") $dest -ErrorAction SilentlyContinue
    }
  }
}

# The whole screen, for a step that waits on something it cannot see.
function Screen-Shot($name) {
  try {
    $b = [Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $g.Dispose(); $bmp.Save((Join-Path $out "$name.png"), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  } catch { Note "note: no picture of the screen for $name ($($_.Exception.Message))" }
}

# The feed, as App release writes it (scripts/updater-feed.mjs), naming one
# setup on this runner; its signature is the file next to it.
function Publish($version, $setup) {
  $name = "setup-$version.exe"
  Copy-Item -LiteralPath $setup (Join-Path $feedDir $name) -Force
  node (Join-Path $repo "scripts\updater-feed.mjs") --version $version --out (Join-Path $feedDir "latest.json") `
    --platform windows-x86_64 --url "http://127.0.0.1:$Port/$name" --sig "$setup.sig" --allow-http
  if ($LASTEXITCODE -ne 0) { Fail "updater-feed.mjs for $version" }
  Note "Feed: $version ($(Split-Path -Leaf $setup))"
}

# Asks Traybay to exit, then waits until none runs.
function Stop-Traybay {
  $p = Start-Process -FilePath $exe -ArgumentList "--exit" -PassThru
  $p.WaitForExit(30000) | Out-Null
  Wait-Until { @(Tray-Copies).Count -eq 0 } 45 "every copy of Traybay exited" | Out-Null
}

# An old copy, started as R0 starts in this run's home.
function Start-Old($path, [string[]]$arguments) {
  if ($RealHome) {
    # A copy outside N8 Tray's install folder uses the real home only when told to.
    if ($path -ne $oldExe) { $arguments = @("--real-home") + $arguments }
    if ($arguments.Count -gt 0) { Start-Process -FilePath $path -ArgumentList $arguments -PassThru } else { Start-Process -FilePath $path -PassThru }
  } else {
    $had = $env:N8TRAY_HOME
    $env:N8TRAY_HOME = $oldHome
    try {
      if ($arguments.Count -gt 0) { Start-Process -FilePath $path -ArgumentList $arguments -PassThru } else { Start-Process -FilePath $path -PassThru }
    } finally { if (-not $had) { Remove-Item env:N8TRAY_HOME -ErrorAction SilentlyContinue } }
  }
}

# ---- the Tauri app's window, through WebDriver (-R0Kind tauri) -----------------
# The app is started here, as a user starts it, with its WebView's debugging
# port open, and msedgedriver attaches to that port. (Launched by
# msedgedriver, the app and everything it starts, the setup and Traybay
# included, would sit in the driver's job and die with it.)
$wdBase = "http://127.0.0.1:4444"
$debugPort = 9333
$script:session = $null
$script:driverProcs = @()
function WD($method, $path, $body) {
  $params = @{ Method = $method; Uri = "$wdBase$path"; ContentType = "application/json"; TimeoutSec = 120 }
  if ($null -ne $body) { $params.Body = ($body | ConvertTo-Json -Depth 10 -Compress) }
  (Invoke-RestMethod @params).value
}
function JS($code) { WD POST "/session/$($script:session)/execute/sync" @{ script = $code; args = @() } }
function Start-Window {
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$debugPort"
  try { $p = Start-Old $oldExe @("--show") } finally { Remove-Item env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue }
  Wait-Until { try { Invoke-RestMethod "http://127.0.0.1:$debugPort/json/version" -TimeoutSec 2 | Out-Null; $true } catch { $false } } 60 "the Tauri app's WebView answers on its debugging port" | Out-Null
  $logBase = Join-Path $out "msedgedriver-$($script:driverProcs.Count + 1)"
  $script:driverProcs += Start-Process -FilePath $NativeDriver -ArgumentList "--port=4444" -NoNewWindow -PassThru `
    -RedirectStandardOutput "$logBase.out.txt" -RedirectStandardError "$logBase.err.txt"
  Wait-Until { try { Invoke-RestMethod "$wdBase/status" -TimeoutSec 2 | Out-Null; $true } catch { $false } } 30 "msedgedriver answers" | Out-Null
  $caps = @{ capabilities = @{ alwaysMatch = @{ browserName = "webview2"; "ms:edgeOptions" = @{ debuggerAddress = "127.0.0.1:$debugPort" } } } }
  $script:session = (WD POST "/session" $caps).sessionId
  $p
}
# Leaves the app running: the session is dropped with the driver.
function Stop-Window {
  $script:session = $null
  foreach ($d in $script:driverProcs) { if (-not $d.HasExited) { Stop-Process -Id $d.Id -Force -ErrorAction SilentlyContinue } }
  $script:driverProcs = @()
}
# Waits for the window's update banner naming $version (the first check runs
# a minute after start), then presses Install as a user does.
function Install-Through-Window($version) {
  $banner = "return [...document.querySelectorAll('.banner.update button')].some((b) => b.textContent.trim() === 'Install');"
  Wait-Until { try { JS $banner } catch { $false } } 180 "the update banner offers Install" | Out-Null
  $text = JS "return document.querySelector('.banner.update')?.textContent ?? '';"
  Note "Banner: $text"
  if ($text -notmatch [regex]::Escape($version)) { Fail "the banner does not name $version" }
  try {
    $png = WD GET "/session/$($script:session)/screenshot" $null
    [IO.File]::WriteAllBytes((Join-Path $out "0.6.0-update-available.png"), [Convert]::FromBase64String($png))
  } catch { Note "note: no picture of the window ($($_.Exception.Message))" }
  JS "[...document.querySelectorAll('.banner.update button')].find((b) => b.textContent.trim() === 'Install').click(); return true;" | Out-Null
}

# ---- Traybay's window (the native shell), through UI Automation --------------
# Opened as a second start does (--show), then Settings and the switch
# (native/tests/e2e/native-e2e.ps1 drives the same controls).
function SignIn-Now {
  $s = Read-Json (Join-Path $newHome "settings.json")
  ($s -and $s.startup -and ($s.startup.launchAtSignIn -is [bool]) -and $s.startup.launchAtSignIn)
}
function Toggle-SignIn-Through-Window {
  $label = "Start at sign-in"
  $tray = @(Tray-Copies)[0]
  $before = Settings-Leaves $newHome
  $want = -not (SignIn-Now)
  $UIA = [Windows.Automation.AutomationElement]
  $find = {
    param($pattern)
    $h = @([BridgeWin]::Visible([uint32]$tray.ProcessId) | Where-Object { [BridgeWin]::Title($_) -eq $product }) | Select-Object -First 1
    if (-not $h) { return }
    foreach ($e in $UIA::FromHandle($h).FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)) {
      try { if ($e.Current.Name -match $pattern -and $e.Current.ControlType -eq [Windows.Automation.ControlType]::Button) { return $e } } catch {}
    }
  }
  $press = {
    param($e)
    $p = $null
    if ($e.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $p.Toggle(); return }
    if ($e.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$p)) { try { $p.Invoke() } catch {}; return }
  }
  $pattern = "^$([regex]::Escape($label))$"
  $onOff = if ($want) { 'on' } else { 'off' }
  for ($try = 1; $try -le 3; $try++) {
    if ($try -gt 1 -and (SignIn-Now) -eq $want) { break }
    Start-Process -FilePath $exe -ArgumentList "--show" | Out-Null
    try {
      $switch = Wait-Until {
        $n = & $find $pattern
        if ($n) { return $n }
        $s = & $find '^Settings$'
        if ($s) { & $press $s } else { $b = & $find '^Back$'; if ($b) { & $press $b } }
        Start-Sleep -Milliseconds 400
      } 20 "the $label switch in Traybay's window"
      & $press $switch
      Wait-Until { (SignIn-Now) -eq $want } 20 "Traybay writes launchAtSignIn = $want to settings.json" | Out-Null
      break
    } catch {
      Note "note: try $try of turning $label $onOff in the window: $($_.Exception.Message)"
      Screen-Shot "window-settings-try-$try"
      if ($try -eq 3) { throw }
    }
  }
  $lost = @(Settings-Lost $before $newHome | Where-Object { -not $_.StartsWith("/startup/launchAtSignIn ") })
  if ($lost.Count -gt 0) { Fail "Traybay's save of launchAtSignIn lost or changed other settings: $($lost -join '; ')" }
  Note "Settings: Traybay's window turned $label $onOff"
}

# ---- the checks after the move ----------------------------------------------------
# Everything section 5 says the update and the first start do. $stage names
# the check in the report; the apps' processes are the ones in $script:pids.
function Check-Renamed($stage) {
  $r = [ordered]@{}
  $copies = Wait-Until { $c = @(Tray-Copies); if ($c.Count -eq 1) { , $c } } 90 "$stage exactly one traybay.exe runs from $installDir"
  $tray = @($copies)[0]
  $r.traybay = "pid $($tray.ProcessId): $($tray.CommandLine)"
  if ((Get-Item -LiteralPath $exe).VersionInfo.InternalName -ne "traybay-native") { Fail "$stage $exe is not Traybay's native shell" }
  $old = @(Old-Copies)
  if ($old.Count -gt 0) { Fail "$stage an n8tray.exe still runs: $(@($old | ForEach-Object { "$($_.ProcessId) $($_.ExecutablePath)" }) -join '; ')" }
  Wait-Until { $s = Status $newHome; $s -and $s.version -eq $R1Version } 90 "$stage the host reports $R1Version in $newHome\status.json" | Out-Null

  # The install: Traybay's alone.
  $traybayEntries = @(Installed-Entries "*Traybay*")
  $oldEntries = @(Installed-Entries "*N8*Tray*")
  if ($traybayEntries.Count -ne 1 -or $oldEntries.Count -ne 0) { Fail "$stage Installed apps: Traybay $($traybayEntries -join '; '); N8 Tray $($oldEntries -join '; ')" }
  if ((Version-Of $uninstallKey) -ne $R1Version) { Fail "$stage Traybay's Installed-apps entry says $(Version-Of $uninstallKey), not $R1Version" }
  $loc = (Get-ItemProperty -Path $uninstallKey).InstallLocation
  if ($loc.Trim('"') -ne $installDir) { Fail "$stage Traybay's InstallLocation is $loc, not $installDir" }
  $r.installedApps = $traybayEntries[0]
  foreach ($gone in $oldPublisherKey, $oldStartLink, $oldDesktopLink) {
    if (Test-Path -LiteralPath $gone) { Fail "$stage N8 Tray's $gone is still there" }
  }
  Wait-Until { -not (Test-Path -LiteralPath $oldInstallDir) } 120 "$stage N8 Tray's install folder $oldInstallDir goes" | Out-Null
  $link = Read-Shortcut $startLink
  if (-not $link -or $link.target -ne $exe -or $link.aumid -ne $aumid) { Fail "$stage Traybay's Start menu shortcut is $(if ($link) { "$($link.target) ($($link.aumid))" } else { 'missing' })" }
  $r.startMenu = "$startLink -> $($link.target), AppUserModelID $($link.aumid); N8 Tray's entry, publisher key, shortcuts and install folder are gone"
  $desk = Read-Shortcut $desktopLink
  if ($script:hadOldDesktop -and (-not $desk -or $desk.target -ne $exe)) { Fail "$stage N8 Tray had a desktop shortcut and Traybay has none in its place" }
  if (-not $script:hadOldDesktop -and $desk) { Fail "$stage Traybay made a desktop shortcut N8 Tray did not have" }
  $r.desktop = if ($desk) { "Traybay's in place of N8 Tray's" } else { "none, as before" }

  # The move. Its last step, the apps' folders, is the host's, after their
  # stop and grace: it ends some seconds after the start.
  $j = $null
  try { $j = Wait-Until { $x = Read-Json (Join-Path $newHome "migration.json"); if ($x -and $x.step -eq "done") { $x } } 120 "$stage migration.json says done" } catch { $j = Read-Json (Join-Path $newHome "migration.json") }
  if (-not $j -or $j.step -ne "done" -or $j.from -ne $oldHome) { Fail "$stage migration.json is $(if ($j) { $j | ConvertTo-Json -Compress } else { 'missing' })" }
  $r.journal = "migration.json: step done, from $($j.from), finished $($j.finished)"
  $lost = @(Settings-Lost $script:settingsBaseline $newHome)
  if ($lost.Count -gt 0) { Fail "$stage settings were lost or changed in the move: $($lost -join '; ')" }
  $r.settings = "all $($script:settingsBaseline.Count) keys of N8 Tray's settings kept with their values"
  $history = Join-Path $newHome "history\$($script:historyDay).csv"
  $h = if (Test-Path -LiteralPath $history) { Get-Content -Raw -LiteralPath $history } else { "" }
  if ($h -notmatch ",traybay,5\.0," -or $h -notmatch ",fake2,7\.0," -or $h -match ",n8tray,") { Fail "$stage the moved history $history is: $h" }
  $r.history = "$($script:historyDay).csv moved, the host's rows under traybay"
  if ((New-Log) -notmatch "N8 Tray $([regex]::Escape($R0Version)) started") { Fail "$stage N8 Tray's log was not carried over into $newHome\logs" }
  # The day of the move (UTC, as the file names): one file with Traybay's
  # start and N8 Tray's lines of that day under their marker. On 0.8.0-rc.1
  # the log's clean-up went by creation time and removed this file two days
  # later, as the oldest (traybay_core::logging::DayLog).
  $moveDay = ([datetime]$j.started).ToUniversalTime().ToString("yyyy-MM-dd")
  $dayFile = Join-Path $newHome "logs\traybay.$moveDay.log"
  $dayText = Wait-Until { if (Test-Path -LiteralPath $dayFile) { $t = Get-Content -Raw -LiteralPath $dayFile; if ($t -match "Traybay $([regex]::Escape($R1Version)) started \(native shell") { $t } } } 60 "$stage $dayFile holds Traybay's start line"
  $oldDay = Join-Path $oldHome "logs\n8tray.$moveDay.log"
  if (Test-Path -LiteralPath $oldDay) {
    $firstOld = @(Get-Content -LiteralPath $oldDay | Where-Object { $_ })[0]
    $carried = "--- N8 Tray's log, moved from n8tray.$moveDay.log ---`n$firstOld"
    if (($dayText -replace "`r", "").IndexOf($carried) -lt 0) { Fail "$stage $dayFile does not hold N8 Tray's lines of $moveDay under their marker" }
  }
  $r.dayLog = "traybay.$moveDay.log holds Traybay's start$(if (Test-Path -LiteralPath $oldDay) { " and N8 Tray's lines of that day" })"
  if (-not (Test-Path -LiteralPath (Join-Path $oldHome "settings.json")) -or -not (Test-Path -LiteralPath (Join-Path $oldHome "modules\fake2.json"))) { Fail "$stage the old folder lost its originals or the contract 2 manifests" }

  # The apps: contract 2 through the bridge, contract 3 natively.
  $f2 = @(App-Processes $fake2Path)
  if ($f2.Count -ne 1 -or $f2[0].ProcessId -ne $script:pids.fake2) { Fail "$stage fake2's process is not pid $($script:pids.fake2) any more: $(@($f2 | ForEach-Object { $_.ProcessId }) -join ', ')" }
  if (@(App-Processes $movedOldPath).Count -ne 0) { Fail "$stage moved still runs from the old apps folder" }
  if (Test-Path -LiteralPath (Join-Path $oldHome "apps")) { Fail "$stage the old apps folder is still there" }
  $moved = Wait-Until { $m = @(App-Processes $movedNewPath); if ($m.Count -eq 1) { $m[0] } } 60 "$stage moved runs from $movedNewPath"
  $script:pids.moved = $moved.ProcessId
  foreach ($id in "fake2", "moved", "fake3") { Wait-Until { App-Running $id } 90 "$stage Traybay sees $id running" | Out-Null }
  $oldLease = Wait-Until { $l = Fresh-Lease $oldRun $tray.ProcessId "fake2"; if ($l -and $l.hosting -contains "moved") { $l } } 60 "$stage the old lease $oldRun\host.json is Traybay's and lists fake2 and moved"
  if ($oldLease.contract -ne "2" -or $oldLease.host -ne "n8tray" -or $oldLease.hosting -contains "fake3") { Fail "$stage the old lease is contract $($oldLease.contract), host $($oldLease.host), hosting $($oldLease.hosting -join ', ')" }
  $newLease = Wait-Until { Fresh-Lease $newRun $tray.ProcessId "fake3" } 60 "$stage the new lease $newRun\host.json lists fake3"
  if ($newLease.contract -ne "3" -or $newLease.host -ne "traybay" -or $newLease.hosting -contains "fake2" -or $newLease.hosting -contains "moved") { Fail "$stage the new lease is contract $($newLease.contract), host $($newLease.host), hosting $($newLease.hosting -join ', ')" }
  $r.contract2 = "fake2 kept pid $($script:pids.fake2); moved runs from $movedNewPath (pid $($moved.ProcessId)); the old lease (contract 2, host n8tray) is pid $($tray.ProcessId)'s, hosting $($oldLease.hosting -join ', ')"
  $r.contract3 = "fake3 (pid $(@(App-Processes $fake3Path)[0].ProcessId)) in the new lease (contract 3, host traybay), hosting $($newLease.hosting -join ', ')"

  if ($RealHome) {
    $run = Wait-Until { Run-Value $product } 60 "$stage Traybay writes its sign-in value"
    if ($run -cne $script:traybayRun) { Fail "$stage the sign-in value Traybay is '$run', not '$($script:traybayRun)'" }
    if (Run-Value $oldProduct) { Fail "$stage the sign-in value N8 Tray is still there: $(Run-Value $oldProduct)" }
    $r.signIn = "Traybay = $run; N8 Tray gone"
    foreach ($leftover in $webViewData, $webViewMeasure) {
      Wait-Until { -not (Test-Path -LiteralPath $leftover) } 330 "$stage Traybay deletes $leftover" | Out-Null
      $said = [regex]::Match((New-Log), "Deleted [^\r\n]*$([regex]::Escape($leftover)) \([^)]*\)")
      if (-not $said.Success) { Fail "$stage $leftover is gone but the log does not say Traybay deleted it" }
    }
    $r.webView = "both WebView folders deleted and logged"
  } else {
    # A home of its own never touches the user's folders or sign-in values.
    foreach ($there in $userOldHome, $userNewHome) { if (Test-Path -LiteralPath $there) { Fail "$stage $there exists: a copy used the real home" } }
    foreach ($value in $oldProduct, $product) { if (Run-Value $value) { Fail "$stage the sign-in value $value was written by a copy in a test home" } }
    $r.realHome = "untouched"
  }
  Copy-Logs $stage
  $results.steps[$stage] = $r
  Note "ok   $stage"
  foreach ($k in $r.Keys) { Note "     $($k): $($r[$k])" }
  $tray
}

# ---- the run ----------------------------------------------------------------------
try {
  foreach ($f in $R0Setup, $R1Setup, "$R1Setup.sig", $FakeV2, $FakeV3) { if (-not (Test-Path -LiteralPath $f)) { Fail "missing: $f" } }
  $already = @(Installed-Entries "*N8*Tray*") + @(Installed-Entries "*Traybay*")
  if ($already.Count -gt 0) { Fail "Installed apps already names N8 Tray or Traybay: $($already -join '; '); this test needs a fresh runner" }
  New-Item -ItemType Directory -Force $feedDir, (Split-Path -Parent $r0Copy) | Out-Null
  $server = Start-Process -FilePath python -ArgumentList "-m", "http.server", "$Port", "--bind", "127.0.0.1", "--directory", $feedDir -PassThru -WindowStyle Hidden
  Wait-Until { try { (Invoke-WebRequest "http://127.0.0.1:$Port/" -UseBasicParsing -TimeoutSec 2).StatusCode -eq 200 } catch { $false } } 30 "the feed server answers" | Out-Null

  # ---- 0. N8 Tray 0.7.0 (R0), installed as a user has it ------------------------
  $script:ownsInstall = $true
  $p = Start-Process -FilePath $R0Setup -ArgumentList "/S" -PassThru
  if (-not $p.WaitForExit(180000)) { Fail "R0's setup did not finish in 180 s" }
  if ($p.ExitCode -ne 0) { Fail "R0's setup exited with $($p.ExitCode)" }
  if ((Version-Of $oldUninstallKey) -ne $R0Version) { Fail "after R0's setup its entry says '$(Version-Of $oldUninstallKey)'" }
  $isNative = (Get-Item -LiteralPath $oldExe).VersionInfo.InternalName -eq "n8tray-native"
  if ($isNative -eq $tauri) { Fail "the old setup installed $(if ($isNative) { 'the native shell' } else { 'the Tauri app' }), not the $R0Kind one" }
  $oldLink = Read-Shortcut $oldStartLink
  if (-not $oldLink -or $oldLink.target -ne $oldExe) { Fail "R0's Start menu shortcut is $(if ($oldLink) { $oldLink.target } else { 'missing' })" }
  $script:hadOldDesktop = Test-Path -LiteralPath $oldDesktopLink
  Copy-Item -LiteralPath $oldExe $r0Copy
  $results.steps["0-r0-installed"] = "N8 Tray $R0Version at $oldExe; Start menu shortcut $($oldLink.aumid); desktop shortcut: $($script:hadOldDesktop)"
  Note "Installed N8 Tray $R0Version at $oldExe; old home $oldHome, new home $newHome"

  # ---- 1. N8 Tray's data folder, as a user's ---------------------------------------
  $v2RunArgs = if ($RealHome) { @() } else { @("--run-dir", $oldRun) }
  $v3RunArgs = if ($RealHome) { @() } else { @("--run-dir", $newRun) }
  # Settings with keys of every kind, one no build knows; "moved" starts at
  # sign-in here so R0 starts it, and is turned off before the update.
  Write-Utf8 (Join-Path $oldHome "settings.json") '{ "schemaVersion": 1, "notifications": false, "startup": { "launchAtSignIn": true }, "history": { "keepDays": 9 }, "apps": { "fake2": { "pinned": true }, "moved": { "autoStart": true } }, "bridgeProbe": { "kept": "by every build", "list": [1, 2, 3] } }'
  # Yesterday's history, written as the host writes it: its own row and an app's.
  $script:historyDay = (Get-Date).ToUniversalTime().AddDays(-1).ToString("yyyy-MM-dd")
  Write-Utf8 (Join-Path $oldHome "history\$($script:historyDay).csv") ("minute,app,memoryMb,privateMb,cpuPercent,gpuMemMb,processes`n{0}T10:00:00Z,n8tray,5.0,3.0,0.10,0.0,1`n{0}T10:00:00Z,fake2,7.0,6.0,0.20,0.0,1`n" -f $script:historyDay)
  New-Item -ItemType Directory -Force (Split-Path -Parent $fake2Path), (Split-Path -Parent $fake3Path), (Split-Path -Parent $movedOldPath) | Out-Null
  Copy-Item -LiteralPath $FakeV2 $fake2Path -Force
  Copy-Item -LiteralPath $FakeV2 $movedOldPath -Force
  Copy-Item -LiteralPath $FakeV3 $fake3Path -Force
  $fake2 = [ordered]@{
    contract = 2; id = "fake2"; name = "Bridge app on contract 2"; version = "1.0.0"; group = "Test"; installDir = (Split-Path -Parent $fake2Path)
    status = [ordered]@{ type = "file"; intervalSeconds = 1 }
    run = [ordered]@{ program = "fakeapp2.exe"; args = @("--id", "fake2", "--status", "file", "--interval-seconds", "1") + $v2RunArgs + @("--exit-after-seconds", "7200"); stop = [ordered]@{ type = "terminate"; graceSeconds = 5 } }
    autoStartDefault = $true
  }
  # Served over HTTP with the control plane's own stop: Traybay may not end
  # an app it did not start (D12; R0's Job Object is gone once R0 exits), so
  # the move stops it the way its manifest says, through the bridge.
  $movedPort = 47321
  $moved = [ordered]@{
    contract = 2; id = "moved"; name = "Bridge app the host installed"; version = "1.0.0"; group = "Test"; installDir = "%N8TRAY_APPS%/moved"
    status = [ordered]@{ type = "http"; url = "http://127.0.0.1:$movedPort/n8/v2/status"; intervalSeconds = 1 }
    run = [ordered]@{ program = "fakemoved.exe"; args = @("--id", "moved", "--status", "http", "--port", "$movedPort", "--interval-seconds", "1") + $v2RunArgs + @("--exit-after-seconds", "7200"); stop = [ordered]@{ type = "http"; graceSeconds = 5 } }
    autoStartDefault = $false
  }
  Write-Utf8 (Join-Path $oldHome "modules\fake2.json") ($fake2 | ConvertTo-Json -Depth 6)
  Write-Utf8 (Join-Path $oldHome "modules\moved.json") ($moved | ConvertTo-Json -Depth 6)
  New-Item -ItemType Directory -Force $oldRun | Out-Null

  if ($RealHome) {
    # R0's sign-in value, as R0 writes it for its install.
    New-Item -Path $runKey -Force -ErrorAction SilentlyContinue | Out-Null
    New-ItemProperty -Path $runKey -Name $oldProduct -Value "`"$oldExe`" --autostart" -PropertyType String -Force | Out-Null
    $script:traybayRun = "String|`"$exe`" --autostart"
    # The Tauri app's WebView folders. R0 deletes the first at each start in
    # the real home, so a file in it stays open while R0 runs (Windows then
    # refuses the rename R0 tries first); R0 does not know the second.
    # The Tauri app's window makes and uses the first itself.
    Write-Utf8 (Join-Path $webViewMeasure "EBWebView\Local State") "{}"
    if (-not $tauri) {
      Write-Utf8 (Join-Path $webViewData "EBWebView\Local State") "{}"
      $script:heldOpen = [IO.File]::Open((Join-Path $webViewData "EBWebView\Local State"), "Open", "Read", "Read")
    }
  }

  # ---- 1b. R0 runs and hosts both contract 2 apps ------------------------------------
  Set-Env "N8TRAY_UPDATE_FEED" $feedUrl
  $r0 = Start-Old $oldExe @()
  Wait-Until { (Log-Text $oldHome) -match "N8 Tray $([regex]::Escape($R0Version)) started" } 60 "R0 starts" | Out-Null
  $script:pids = @{}
  foreach ($pair in @(@("fake2", $fake2Path), @("moved", $movedOldPath))) {
    $proc = Wait-Until { $f = @(App-Processes $pair[1]); if ($f.Count -eq 1) { $f[0] } } 60 "R0 starts $($pair[0])"
    $script:pids[$pair[0]] = $proc.ProcessId
  }
  $r0Lease = Wait-Until { $l = Fresh-Lease $oldRun $r0.Id "fake2"; if ($l -and $l.hosting -contains "moved") { $l } } 60 "R0's lease hosts fake2 and moved"
  $results.steps["1-r0-hosts"] = "R0 pid $($r0.Id) hosts $($r0Lease.hosting -join ', ') (fake2 pid $($script:pids.fake2), moved pid $($script:pids.moved))"
  Note "R0 hosts $($r0Lease.hosting -join ', ')"

  # ---- 2. R0 updates itself to Traybay (R1) ------------------------------------------
  # Traybay's first start, wherever the setup starts it from, gets this run's
  # variables from the user's environment.
  Set-Env "TRAYBAY_UPDATE_FEED" $feedUrl
  if (-not $RealHome) {
    Set-Env "N8TRAY_HOME" $oldHome
    Set-Env "TRAYBAY_HOME" $newHome
    Set-Env "TRAYBAY_BRIDGE_HOME" $oldHome
  }
  if ($Crash) { Set-Env "TRAYBAY_TEST_MIGRATION_CRASH" $Crash }
  Publish $R1Version $R1Setup
  # R0 exits (the apps keep running); "moved" no longer starts at sign-in, so
  # only the move's own restart can start it again.
  $p = Start-Old $oldExe @("--exit")
  $p.WaitForExit(30000) | Out-Null
  Wait-Until { $r0.HasExited } 45 "R0 exits" | Out-Null
  if ($HeldTools) {
    # Started by hand, named by no manifest: no host knows it as an app's.
    New-Item -ItemType Directory -Force (Split-Path -Parent $holderOldPath) | Out-Null
    Copy-Item -LiteralPath $FakeV2 $holderOldPath -Force
    $script:holder = Start-Process -FilePath $holderOldPath -WindowStyle Hidden -PassThru -ArgumentList @(
      "--id", "holder", "--status", "file", "--interval-seconds", "1", "--run-dir", (Join-Path $Work "holder-run"), "--exit-after-seconds", "7200")
    Wait-Until { @(App-Processes $holderOldPath).Count -eq 1 } 30 "the program in the old tools folder runs" | Out-Null
    Note "H. $holderOldPath runs (pid $($script:holder.Id)), named by no manifest"
  }
  Set-Setting $oldHome "apps.moved.autoStart" "false"
  $script:settingsBaseline = Settings-Leaves $oldHome
  foreach ($k in "/bridgeProbe/kept", "/bridgeProbe/list", "/apps/moved/autoStart", "/startup/launchAtSignIn") {
    if (-not $script:settingsBaseline.ContainsKey($k)) { Fail "the settings baseline lacks $($k): $(@($script:settingsBaseline.Keys | Sort-Object) -join ', ')" }
  }
  $startsBefore = Traybay-Starts
  $pressed = Get-Date
  if ($tauri) {
    # The Tauri app's window, its banner and Install, as a user updates it.
    $updater = Start-Window
    Install-Through-Window $R1Version
    if ($RealHome -and -not (Test-Path -LiteralPath $webViewData)) { Fail "the Tauri app's window left no WebView folder $($webViewData): its deletion would prove nothing" }
    Wait-Until { @(Old-Copies).Count -eq 0 } 180 "the Tauri app exits for the setup" | Out-Null
    Stop-Window
  } else {
    # What Install in R0's window runs, from R0 as the user starts it.
    $updater = Start-Old $oldExe @("--install-update", "--autostart")
    Wait-Until { $updater.HasExited } 180 "R0 exits for the setup" | Out-Null
    if ($updater.ExitCode -ne 0) { Fail "R0 exited with $($updater.ExitCode) for the update" }
    if ((Log-Text $oldHome) -notmatch "Starting the setup: `"[^`"]+`" /P /UPDATE /R /ARGS --autostart") { Fail "R0 did not start R1's setup with /P /UPDATE /R /ARGS --autostart" }
  }
  if ($script:heldOpen) { $script:heldOpen.Dispose(); $script:heldOpen = $null }
  Wait-Until { (Version-Of $uninstallKey) -eq $R1Version } 240 "R1's setup installs Traybay $R1Version" | Out-Null
  Note "2. R0 installed Traybay $R1Version through its updater ($([math]::Round(((Get-Date) - $pressed).TotalSeconds)) s)"

  if ($Crash) {
    # The first start ends after the step; the next start, without the
    # variable, finishes the move.
    $line = "Test: the process ends on purpose after the move's $Crash step"
    Wait-Until { (New-Log) -match [regex]::Escape($line) } 120 "Traybay's first start ends after the move's $Crash step" | Out-Null
    Wait-Until { @(Tray-Copies).Count -eq 0 } 30 "the crashed start is gone" | Out-Null
    $j = Read-Json (Join-Path $newHome "migration.json")
    $want = if ($Crash -eq "copy") { "move" } else { "done" }
    if (-not $j -or $j.step -ne $want) { Fail "after a crash after $Crash migration.json says $(if ($j) { $j.step } else { 'nothing' }), not $want" }
    Clear-Env "TRAYBAY_TEST_MIGRATION_CRASH"
    Copy-Logs "crashed-after-$Crash"
    $results.steps["2-crash"] = "the first start ended after the $Crash step (journal: $($j.step)); started again from the Start menu's target"
    Note "2. Crashed after $Crash as asked; starting Traybay again"
    Start-Process -FilePath $exe | Out-Null
  }
  Wait-Until { (Traybay-Starts) -gt $startsBefore } 120 "Traybay starts" | Out-Null

  # The contract 3 app, dropped into Traybay's modules folder.
  $fake3 = [ordered]@{
    contract = 3; id = "fake3"; name = "Bridge app on contract 3"; version = "1.0.0"; group = "Test"; installDir = (Split-Path -Parent $fake3Path)
    status = [ordered]@{ type = "file"; intervalSeconds = 1 }
    run = [ordered]@{ program = "fakeapp3.exe"; args = @("--id", "fake3", "--status", "file", "--interval-seconds", "1") + $v3RunArgs + @("--exit-after-seconds", "7200"); stop = [ordered]@{ type = "terminate"; graceSeconds = 5 } }
    autoStartDefault = $true
  }
  Write-Utf8 (Join-Path $newHome "modules\fake3.json") ($fake3 | ConvertTo-Json -Depth 6)

  # ---- H. A program Traybay may not stop holds the old tools folder ----------------------
  if ($HeldTools) {
    $why = "is not an app Traybay can stop"
    $problem = Wait-Until {
      $s = Status $newHome
      if ($s) { @($s.problems | Where-Object { $_.message -match [regex]::Escape($why) }) | Select-Object -First 1 }
    } 150 "H Details says a program Traybay cannot stop holds the old folders"
    if ($problem.message -notmatch "holder\.exe") { Fail "H the Details line does not name the program: $($problem.message)" }
    $j = Read-Json (Join-Path $newHome "migration.json")
    if (-not $j -or $j.step -ne "move") { Fail "H migration.json says $(if ($j) { $j.step } else { 'nothing' }), not move" }
    foreach ($folder in "apps", "tools") {
      if (-not (Test-Path -LiteralPath (Join-Path $oldHome $folder))) { Fail "H the old $folder folder was moved while a program still ran from tools" }
    }
    $log = New-Log
    if ($log -match "stopped to move its folder") { Fail "H Traybay stopped an app although the move could not happen" }
    $m = @(App-Processes $movedOldPath)
    if ($m.Count -ne 1 -or $m[0].ProcessId -ne $script:pids.moved) { Fail "H moved does not keep its process $($script:pids.moved) in the old apps folder: $(@($m | ForEach-Object { $_.ProcessId }) -join ', ')" }
    $f2 = @(App-Processes $fake2Path)
    if ($f2.Count -ne 1 -or $f2[0].ProcessId -ne $script:pids.fake2) { Fail "H fake2 does not keep its process $($script:pids.fake2)" }
    foreach ($id in "fake2", "moved") { Wait-Until { App-Running $id } 60 "H Traybay sees $id running" | Out-Null }
    Copy-Logs "held"
    $results.steps["H-held"] = "Details: $($problem.message); journal: move; moved kept pid $($script:pids.moved) in $movedOldPath; nothing stopped"
    Note "ok   H the move waits: $($problem.message)"

    # The program goes; the next start moves both folders.
    Stop-Traybay
    Stop-Process -Id $script:holder.Id -Force
    Wait-Until { @(App-Processes $holderOldPath).Count -eq 0 } 30 "the program in the old tools folder is gone" | Out-Null
    $startsBefore = Traybay-Starts
    Start-Process -FilePath $exe | Out-Null
    Wait-Until { (Traybay-Starts) -gt $startsBefore } 60 "Traybay starts again after the program left" | Out-Null
  }

  $tray = Check-Renamed "3-renamed"
  if ($HeldTools) {
    if (-not (Test-Path -LiteralPath $holderNewPath) -or (Test-Path -LiteralPath (Join-Path $oldHome "tools"))) { Fail "H the old tools folder did not move to $(Split-Path -Parent (Split-Path -Parent $holderNewPath))" }
    $results.steps["3-renamed"].tools = "the old tools folder moved to $(Split-Path -Parent (Split-Path -Parent $holderNewPath)) once the program was gone"
  }

  # ---- R1. The sign-in value follows the setting --------------------------------------
  if ($RealHome) {
    $log = New-Log
    if ($log -notmatch "Removed N8 Tray's sign-in entry") { Fail "R1 the log does not say the old sign-in value was removed" }
    Toggle-SignIn-Through-Window
    Wait-Until { -not (Run-Value $product) } 20 "Traybay removes its sign-in value" | Out-Null
    Toggle-SignIn-Through-Window
    $written = Wait-Until { Run-Value $product } 20 "Traybay writes its sign-in value again"
    if ($written -cne $script:traybayRun) { Fail "R1 Traybay wrote '$written', not '$($script:traybayRun)'" }
    if (Run-Value $oldProduct) { Fail "R1 the old sign-in value is back" }
    $script:settingsBaseline = Settings-Leaves $newHome
    $results.steps["R1-sign-in"] = "turned off and on in Traybay's window; the value is $written; N8 Tray's stays gone"
    Note "ok   R1 sign-in value: $written"
  }

  if ($tauri) {
    $results.passed = $true
    Note "Every rename check passed (from the Tauri app $R0Version; step 4 is R0's)"
    return
  }

  # ---- 4a. An old copy started while Traybay runs ----------------------------------------
  $copy = Start-Old $r0Copy @()
  Wait-Until { $copy.HasExited } 60 "the old copy exits while Traybay holds the old host lock" | Out-Null
  if ($copy.ExitCode -eq 0) { Fail "4a the old copy exited with 0: it should not have been able to start" }
  if ((Log-Text $oldHome) -notmatch "another N8 Tray is running") { Fail "4a the old copy's log does not say another N8 Tray runs" }
  if (-not (Fresh-Lease $oldRun $tray.ProcessId "fake2") -or -not (Fresh-Lease $newRun $tray.ProcessId "fake3")) { Fail "4a Traybay no longer holds both leases" }
  if (@(Tray-Copies).Count -ne 1 -or @(Tray-Copies)[0].ProcessId -ne $tray.ProcessId) { Fail "4a Traybay is not the same process any more" }
  $results.steps["4a-old-copy-while-running"] = "the old copy (pid $($copy.Id)) exited with $($copy.ExitCode): another N8 Tray is running; Traybay pid $($tray.ProcessId) kept both leases"
  Note "ok   4a the old copy exited by itself ($($copy.ExitCode))"

  # ---- 4b. An old copy started while Traybay does not run ---------------------------------
  Stop-Traybay
  $script:oldCopyProc = Start-Old $r0Copy @()
  Wait-Until { Fresh-Lease $oldRun $script:oldCopyProc.Id "fake2" } 90 "the old copy hosts fake2 from the old folder" | Out-Null
  $pointed = "left alone"
  if ($RealHome) {
    try { $pointed = Wait-Until { $v = Run-Value $oldProduct; if ($v) { "written: $v" } } 20 "the old copy writes its own sign-in value" } catch { Note "note: $($_.Exception.Message)" }
  }
  $startsBefore = Traybay-Starts
  Start-Process -FilePath $exe | Out-Null
  Wait-Until { $script:oldCopyProc.HasExited } 45 "the old copy exits when Traybay asks" | Out-Null
  Wait-Until { (Traybay-Starts) -gt $startsBefore } 60 "Traybay starts after the old copy left" | Out-Null
  $log = New-Log
  if ($log -notmatch "An earlier N8 Tray runs \(N8TrayNative-[0-9a-f]+\); asking it to exit" -or $log -notmatch "The earlier N8 Tray exited") { Fail "4b Traybay's log does not say it asked the old copy to exit" }
  $tray = Check-Renamed "4b-old-copy-asked-to-exit"
  $results.steps["4b-old-copy-asked-to-exit"].oldCopy = "pid $($script:oldCopyProc.Id) hosted fake2, then exited with $($script:oldCopyProc.ExitCode) when Traybay asked; its sign-in value: $pointed"

  $results.passed = $true
} catch {
  $results.passed = $false
  $results.error = "$_"
  Note "$_"
  Note ($_.ScriptStackTrace)
  Screen-Shot "at-failure"
  Copy-Logs "at-failure"
  try {
    Note "Installed apps: $((@(Installed-Entries '*N8*Tray*') + @(Installed-Entries '*Traybay*')) -join '; ')"
    Note "Traybay copies: $(@(Tray-Copies | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join '; ')"
    Note "Old copies: $(@(Old-Copies | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join '; ')"
    Note "migration.json: $(Get-Content -Raw -LiteralPath (Join-Path $newHome 'migration.json') -ErrorAction SilentlyContinue)"
    Note "Sign-in values: N8 Tray '$(Run-Value $oldProduct)', Traybay '$(Run-Value $product)'"
  } catch {}
} finally {
  Stop-Window
  if ($script:heldOpen) { $script:heldOpen.Dispose() }
  foreach ($c in @(Tray-Copies) + @(Old-Copies)) { Stop-Process -Id $c.ProcessId -Force -ErrorAction SilentlyContinue }
  foreach ($path in $fake2Path, $fake3Path, $movedOldPath, $movedNewPath, $holderOldPath, $holderNewPath) { foreach ($c in App-Processes $path) { Stop-Process -Id $c.ProcessId -Force -ErrorAction SilentlyContinue } }
  if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
  # Only the installs this run made: a refusal at the start leaves what was there.
  if ($script:ownsInstall) {
    foreach ($uninstaller in (Join-Path $installDir "uninstall.exe"), (Join-Path $oldInstallDir "uninstall.exe")) {
      if (Test-Path -LiteralPath $uninstaller) {
        $u = Start-Process -FilePath $uninstaller -ArgumentList "/S" -PassThru
        if (-not $u.WaitForExit(120000)) { Note "the final uninstall of $uninstaller did not end in 120 s"; Stop-Process -Id $u.Id -Force -ErrorAction SilentlyContinue }
      }
    }
  }
  foreach ($name in $script:setUserEnv) { Clear-Env $name }
  $results | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $out "report.json")
}
if (-not $results.passed) { exit 1 }
Note "Every rename check passed"
