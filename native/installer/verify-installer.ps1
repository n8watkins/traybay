<#
.SYNOPSIS
  Checks Traybay's installer against a real N8 Tray 0.6.0 install, and its flags. For a CI runner.

.DESCRIPTION
  Part 1, "the move from N8 Tray 0.6.0": installs the 0.6.0 installer (the one users have, a Tauri
  NSIS build of N8 Tray), records what it left behind, uninstalls it, installs ours the same way,
  records that and compares it with 0.6.0's record under Traybay's names (folder, exe,
  Installed-apps key, shortcuts, AppUserModelID). The record is: the install folder and its file
  names, every value of the Installed-apps key and of the publisher key, the Start menu and desktop
  shortcuts (target, arguments, working folder, icon, AppUserModelID). The version, the size and
  the folder's own path are normalised; everything else must be equal. Then ours runs over 0.6.0
  with /P /UPDATE, as 0.6.x's updater runs it: the result is that same Traybay install, with no
  N8 Tray entry, shortcut or install folder left.

  Part 2, "the flags": builds two test installers under another name and version ("Traybay CI",
  with cmd.exe standing in for the app) and checks /P /UPDATE /R /ARGS, that only the traybay.exe of
  the install folder is closed, that an update keeps what the user changed, and that the
  uninstaller keeps %LOCALAPPDATA%\Traybay (checked on a runner only; -FlagsOnly runs part 2 on a PC
  under the test name, without part 1 and without touching that folder).

  It installs and uninstalls for real, in the current user's profile. It refuses to run where a
  "Traybay" install, or a %LOCALAPPDATA%\Traybay folder, already exists, unless GITHUB_ACTIONS is
  set (a runner is thrown away), and part 2 only ever uses the test name.

.EXAMPLE
  verify-installer.ps1 -Baseline "N8 Tray_0.6.0_x64-setup.exe" -Exe native\target\release\traybay.exe -Work C:\work
#>
param(
    [Parameter(Mandatory = $true)][string]$Baseline,
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Work,
    [string]$Makensis = "",
    [switch]$SkipFlags,
    [switch]$FlagsOnly
)
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot

$Baseline = (Resolve-Path -LiteralPath $Baseline).Path
$Exe = (Resolve-Path -LiteralPath $Exe).Path
New-Item -ItemType Directory -Force -Path $Work | Out-Null
$Work = (Resolve-Path -LiteralPath $Work).Path

$uninstRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
$hostData = Join-Path $env:LOCALAPPDATA "Traybay"

if (-not $env:GITHUB_ACTIONS -and -not $FlagsOnly) {
    if ((Test-Path -LiteralPath "$uninstRoot\Traybay") -or (Test-Path -LiteralPath $hostData)) {
        throw "refusing to run: an Traybay install or $hostData exists and this is not a CI runner"
    }
}

# ---- reading what an install left behind ---------------------------------------------------

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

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

function Read-Shortcut([string]$path, [string]$instDir) {
    if (-not (Test-Path -LiteralPath $path)) { return "absent" }
    $sh = New-Object -ComObject WScript.Shell
    $l = $sh.CreateShortcut($path)
    $norm = { param($t) if ($t) { $t.Replace($instDir, "<INSTDIR>") } else { "" } }
    [ordered]@{
        target  = & $norm $l.TargetPath
        args    = $l.Arguments
        workdir = & $norm $l.WorkingDirectory
        icon    = & $norm $l.IconLocation
        window  = $l.WindowStyle
        aumid   = [LinkAumid]::Read($path)
    }
}

function Read-Key([string]$path, [string]$instDir) {
    if (-not (Test-Path -LiteralPath $path)) { return "absent" }
    $k = Get-Item -LiteralPath $path
    $out = [ordered]@{}
    foreach ($n in ($k.GetValueNames() | Sort-Object)) {
        $kind = $k.GetValueKind($n)
        $v = $k.GetValue($n)
        $label = if ($n -eq "") { "(default)" } else { $n }
        # The version and the size differ between two builds by nature; the size is checked on its own.
        if ($n -in @("DisplayVersion", "EstimatedSize")) { $v = "<varies>" }
        elseif ($v -is [string]) { $v = $v.Replace($instDir, "<INSTDIR>") }
        $out["$label [$kind]"] = $v
    }
    $out
}

function Get-Snapshot([string]$name, [string]$publisher) {
    $key = "$uninstRoot\$name"
    $manu = "HKCU:\Software\$publisher\$name"
    $instDir = (Get-ItemProperty -LiteralPath $manu -ErrorAction SilentlyContinue).'(default)'
    if (-not $instDir) { $instDir = Join-Path $env:LOCALAPPDATA $name }
    $sm = Join-Path ([Environment]::GetFolderPath("Programs")) "$name.lnk"
    $desk = Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "$name.lnk"
    $files = if (Test-Path -LiteralPath $instDir) {
        @(Get-ChildItem -LiteralPath $instDir -Recurse -Force | ForEach-Object { $_.FullName.Substring($instDir.Length).TrimStart('\').ToLowerInvariant() } | Sort-Object)
    } else { @("(no folder)") }
    [ordered]@{
        installFolderUnderLocalAppData = if ($instDir.StartsWith($env:LOCALAPPDATA)) { $instDir.Substring($env:LOCALAPPDATA.Length).TrimStart('\') } else { $instDir }
        files            = $files
        installedApps    = Read-Key $key $instDir
        publisherKey     = Read-Key $manu $instDir
        startMenuLink    = Read-Shortcut $sm $instDir
        desktopLink      = Read-Shortcut $desk $instDir
    }
}

function To-Json($o) { $o | ConvertTo-Json -Depth 6 }

# ---- running installers ---------------------------------------------------------------------

function Run([string]$file, [string]$arguments, [int]$timeoutSec = 120) {
    $code = Run-Code $file $arguments $timeoutSec
    if ($code -ne 0) { throw "$file exited with $code" }
}

# Runs an installer and returns its exit code; a hang is an error (with what was on screen).
function Run-Code([string]$file, [string]$arguments, [int]$timeoutSec = 120) {
    Write-Host "> $(Split-Path -Leaf $file) $arguments"
    $p = Start-Process -FilePath $file -ArgumentList $arguments -PassThru
    if (-not $p.WaitForExit($timeoutSec * 1000)) {
        # A hang is a dialog or a lock: say which windows and which processes were there.
        Write-Host "---- processes with a window, and the installer's children, at the time-out ----"
        Get-Process | Where-Object { $_.MainWindowTitle } | ForEach-Object { Write-Host ("{0} [{1}] '{2}'" -f $_.ProcessName, $_.Id, $_.MainWindowTitle) }
        Get-CimInstance Win32_Process | Where-Object { $_.ParentProcessId -eq $p.Id } | ForEach-Object { Write-Host ("child {0} [{1}]" -f $_.Name, $_.ProcessId) }
        $p.Kill()
        throw "$file did not finish in $timeoutSec s"
    }
    return $p.ExitCode
}

function Uninstall([string]$name) {
    $cmd = (Get-ItemProperty -LiteralPath "$uninstRoot\$name").UninstallString.Trim('"')
    $dir = Split-Path -Parent $cmd
    # _?= runs the uninstaller in place, so this call waits for it; it cannot delete itself then.
    Run $cmd "/S _?=$dir"
    Remove-Item -LiteralPath $cmd -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue
}

function Assert([bool]$ok, [string]$what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}

function Wait-Until([scriptblock]$cond, [int]$seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 200 }
    return (& $cond)
}

# ---- part 1: the move from N8 Tray 0.6.0 ----------------------------------------------------
#
# Traybay is N8 Tray under its new name (docs/NATIVE-SWITCH.md, "The install itself, on Windows"):
# its install must be 0.6.0's with the names changed (folder, exe, Installed-apps key, shortcuts and
# AppUserModelID), and installing it over 0.6.0 as 0.6.x's updater does (/P /UPDATE) must leave
# exactly that install and nothing of N8 Tray's.

$oldName = "N8 Tray"

# 0.6.0's install with Traybay's names: what ours must equal.
function Renamed([string]$json) {
    ($json -replace '("installFolderUnderLocalAppData":\s*)"N8 Tray"', '$1"Programs\\Traybay"').
        Replace("com.n8watkins.n8tray", "dev.n8builds.traybay").
        Replace("n8tray.exe", "traybay.exe").
        Replace("N8 Tray", "Traybay")
}

function Assert-Same([string]$expected, [string]$actual, [string]$what) {
    # Text equality decides (order matters); Compare-Object only helps to print what differs.
    if ($expected -ceq $actual) { Write-Host "ok: $what"; return }
    Compare-Object ($expected -split "`r?`n") ($actual -split "`r?`n") |
        ForEach-Object { Write-Host ("{0} {1}" -f $_.SideIndicator, $_.InputObject) }
    throw "FAILED: $what (<= only in the first, => only in the second; an empty list means the order differs)"
}

function Assert-NoOldInstall([string]$what) {
    $oldDir = Join-Path $env:LOCALAPPDATA $oldName
    Assert (-not (Test-Path -LiteralPath "$uninstRoot\$oldName")) "${what}: no $oldName Installed-apps entry"
    Assert (-not (Test-Path -LiteralPath "HKCU:\Software\n8builds.dev\$oldName")) "${what}: no $oldName publisher key"
    Assert (-not (Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath("Programs")) "$oldName.lnk"))) "${what}: no $oldName Start menu shortcut"
    Assert (-not (Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "$oldName.lnk"))) "${what}: no $oldName desktop shortcut"
    Assert (-not (Test-Path -LiteralPath $oldDir)) "${what}: no $oldDir"
}

if (-not $FlagsOnly) {
$ours = & "$here\build-installer.ps1" -Exe $Exe -Out (Join-Path $Work "ours") -Makensis $Makensis | Select-Object -Last 1
$oursPath = ($ours -replace '^built (.*) \(\d+ bytes\)$', '$1')
Assert (Test-Path -LiteralPath $oursPath) "our installer was built: $oursPath"

Run $Baseline "/S"
$base = Get-Snapshot $oldName "n8builds.dev"
Uninstall $oldName
Assert (-not (Test-Path -LiteralPath "$uninstRoot\$oldName")) "0.6.0's uninstaller removed its Installed-apps entry"

Run $oursPath "/S"
$mine = Get-Snapshot "Traybay" "n8builds.dev"

$baseJson = Renamed (To-Json $base)
$mineJson = To-Json $mine
Set-Content -LiteralPath (Join-Path $Work "install-0.6.0-renamed.json") -Value $baseJson
Set-Content -LiteralPath (Join-Path $Work "install-traybay.json") -Value $mineJson
Write-Host "---- 0.6.0 install, names changed ----"; Write-Host $baseJson
Write-Host "---- Traybay install ----"; Write-Host $mineJson
Assert-Same $baseJson $mineJson "a fresh Traybay install equals a fresh 0.6.0 install with Traybay's names"
Assert ((To-Json $mine) -notmatch '(?i)n8 ?tray') "a fresh Traybay install names nothing of N8 Tray"
$exeKb = [math]::Floor((Get-Item -LiteralPath $Exe).Length / 1024)
$size = (Get-ItemProperty -LiteralPath "$uninstRoot\Traybay").EstimatedSize
Assert ($size -ge $exeKb) "EstimatedSize ($size kB) covers the exe ($exeKb kB)"

Uninstall "Traybay"
Assert (-not (Test-Path -LiteralPath "$uninstRoot\Traybay")) "our uninstaller removed the Installed-apps entry"
Assert (-not (Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath("Programs")) "Traybay.lnk"))) "our uninstaller removed the Start menu shortcut"

# The move itself: what 0.6.x's updater does, our installer run over a 0.6.0 install with
# /P /UPDATE. The result must be that fresh Traybay install, with nothing of N8 Tray's left
# (the data folder %LOCALAPPDATA%\N8Tray aside: the first start moves it).
Run $Baseline "/S"
$before = Renamed (To-Json (Get-Snapshot $oldName "n8builds.dev"))
Run $oursPath "/P /UPDATE"
Assert-NoOldInstall "our /P /UPDATE over a 0.6.0 install"
$after = To-Json (Get-Snapshot "Traybay" "n8builds.dev")
Assert-Same $before $after "our /P /UPDATE over a 0.6.0 install leaves Traybay's install with 0.6.0's shortcuts"
Assert ((Get-ItemProperty -LiteralPath "$uninstRoot\Traybay").DisplayVersion -eq (Get-Item -LiteralPath $oursPath).VersionInfo.ProductVersion) "the update wrote our version under Traybay's key"
Uninstall "Traybay"
Assert (-not (Test-Path -LiteralPath "$uninstRoot\Traybay")) "the uninstaller of the updated install removed the entry"

}
if ($SkipFlags) { Write-Host "part 2 skipped"; exit 0 }

# ---- part 2: the flags ----------------------------------------------------------------------

$testName = "Traybay CI"
$testRoot = Join-Path $env:LOCALAPPDATA "Programs\$testName"
$cmdExe = Join-Path $env:SystemRoot "System32\cmd.exe"
Copy-Item -LiteralPath $cmdExe -Destination (Join-Path $Work "fake.exe") -Force
$fake = Join-Path $Work "fake.exe"

function Build-Test([string]$version) {
    $o = & "$here\build-installer.ps1" -Exe $fake -Out (Join-Path $Work "test") -TestName $testName -Version $version -Makensis $Makensis | Select-Object -Last 1
    $o -replace '^built (.*) \(\d+ bytes\)$', '$1'
}
$v1 = Build-Test "9.0.0"
$v2 = Build-Test "9.1.0"
# A prerelease version (the rc channel's): it must build, and DisplayVersion carries it whole.
$v3 = Build-Test "9.2.0-rc.1"
$v4 = Build-Test "9.3.0"

# The host's own folder is only touched on a runner; on a PC the check is left out.
$checkHost = [bool]$env:GITHUB_ACTIONS
$createdHostData = $false
if ($checkHost) {
    if (-not (Test-Path -LiteralPath $hostData)) {
        New-Item -ItemType Directory -Path $hostData | Out-Null
        $createdHostData = $true
    }
    Set-Content -LiteralPath (Join-Path $hostData "keep.txt") -Value "the host's data"
}

try {
    $sm = Join-Path ([Environment]::GetFolderPath("Programs")) "$testName.lnk"
    $desk = Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "$testName.lnk"

    # Fresh install with /P: passive, makes both shortcuts, does not start the app without /R.
    Run $v1 "/P"
    Assert (Test-Path -LiteralPath (Join-Path $testRoot "traybay.exe")) "/P installed traybay.exe into %LOCALAPPDATA%\Programs\$testName"
    Assert ((Test-Path -LiteralPath $sm) -and (Test-Path -LiteralPath $desk)) "/P made the Start menu and desktop shortcuts"
    Assert ([LinkAumid]::Read($sm) -eq "test.traybayci") "the shortcut carries the product's AppUserModelID"
    Assert (-not (Get-Process | Where-Object { $_.Path -eq (Join-Path $testRoot "traybay.exe") })) "without /R the app was not started"

    # A running app from the install folder, and a decoy with the same name from another folder.
    $decoyDir = Join-Path $Work "decoy"
    New-Item -ItemType Directory -Force -Path $decoyDir | Out-Null
    Copy-Item -LiteralPath $cmdExe -Destination (Join-Path $decoyDir "traybay.exe") -Force
    $sleep = "/c ping -n 300 127.0.0.1 > nul"
    $mine = Start-Process -FilePath (Join-Path $testRoot "traybay.exe") -ArgumentList $sleep -PassThru -WindowStyle Hidden
    $decoy = Start-Process -FilePath (Join-Path $decoyDir "traybay.exe") -ArgumentList $sleep -PassThru -WindowStyle Hidden
    $other = Start-Process -FilePath $cmdExe -ArgumentList $sleep -PassThru -WindowStyle Hidden

    # The user removes the Start menu shortcut and adds a sign-in entry; an update keeps both as they are.
    Remove-Item -LiteralPath $sm
    $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    Set-ItemProperty -LiteralPath $runKey -Name $testName -Value "`"$testRoot\traybay.exe`" --hidden"

    $marker = Join-Path $Work "started.txt"
    Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
    # What Tauri's updater runs: /P /UPDATE /R /ARGS <the app's arguments>. Here the "app" is cmd.exe
    # and its arguments write a marker file, so the start is observable.
    Run $v2 "/P /UPDATE /R /ARGS /c echo started with args> `"$marker`""

    Assert (Wait-Until { Test-Path -LiteralPath $marker }) "/R started the app again with the /ARGS arguments"
    Assert ((Get-Content -LiteralPath $marker -Raw).Trim() -eq "started with args") "the arguments arrived whole"
    Assert ($mine.HasExited) "the traybay.exe of the install folder was closed"
    Assert (-not $decoy.HasExited) "an traybay.exe from another folder was left running"
    Assert (-not $other.HasExited) "another process (cmd.exe) was left running"
    Assert ((Get-ItemProperty -LiteralPath "$uninstRoot\$testName").DisplayVersion -eq "9.1.0") "/UPDATE wrote the new version under the same key"
    Assert (-not (Test-Path -LiteralPath $sm)) "/UPDATE did not bring back the removed Start menu shortcut"
    Assert ((Get-ItemProperty -LiteralPath $runKey).$testName -like "*--hidden") "/UPDATE kept the sign-in entry"
    Assert ((Get-ChildItem -LiteralPath $uninstRoot | Where-Object { $_.PSChildName -like "$testName*" }).Count -eq 1) "exactly one Installed-apps entry"

    # /ARGS with quoting and an argument that has spaces, and a prerelease version.
    Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
    Run $v3 "/P /UPDATE /R /ARGS /c echo `"two words`" and more> `"$marker`""
    Assert (Wait-Until { Test-Path -LiteralPath $marker }) "/R started the app again after a prerelease update"
    Assert ((Get-Content -LiteralPath $marker -Raw).Trim() -eq '"two words" and more') "quoted arguments with spaces arrived whole"
    Assert ((Get-ItemProperty -LiteralPath "$uninstRoot\$testName").DisplayVersion -eq "9.2.0-rc.1") "DisplayVersion carries the prerelease whole"

    # An exe that cannot be written or deleted. A deny rule on the file (and on deleting it from its
    # folder) stands in for a lock: a lock held by the app itself is cleared by the Restart Manager,
    # which closes the app, so it cannot be kept in place on a runner.
    $lockedExe = Join-Path $testRoot "traybay.exe"
    $user = "$env:USERDOMAIN\$env:USERNAME"
    # Size and time, not a hash: the deny rule may keep this script from reading the file's content.
    $stampBefore = { $i = Get-Item -LiteralPath $lockedExe; "$($i.Length) $($i.LastWriteTimeUtc.Ticks)" }
    $before = & $stampBefore
    # Only deleting is denied (the install replaces the exe by deleting it and renaming a new one
    # into place); reading and starting it must keep working, as with a real lock.
    & icacls $lockedExe /deny "${user}:(D)" | Out-Null
    & icacls $testRoot /deny "${user}:(DC)" | Out-Null
    Write-Host "---- rules on the exe and its folder ----"
    & icacls $lockedExe
    & icacls $testRoot
    try { [IO.File]::OpenRead($lockedExe).Dispose(); Write-Host "the exe can be read" } catch { Write-Host "the exe can NOT be read: $_" }
    try {
        # Install: no hang (a box would wait for a click), a failure, the old exe intact, the old
        # version still recorded, and the app that was there started again because /R was given.
        Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
        $code = Run-Code $v4 "/P /UPDATE /R /ARGS /c echo restarted> `"$marker`"" 60
        Assert ($code -ne 0) "an update over an exe that cannot be written fails (exit code $code), without hanging"
        Assert ((& $stampBefore) -eq $before) "the old exe is intact (same size and time)"
        Assert ((Get-ItemProperty -LiteralPath "$uninstRoot\$testName").DisplayVersion -eq "9.2.0-rc.1") "the failed update left the recorded version alone"
        # (The deny rule also keeps the exe from being read, so it cannot be started here either:
        # the restart after a failed install is checked below, with a different failure.)

        # Uninstall: it fails too, and keeps the Installed-apps entry, the uninstaller and the exe.
        $un = (Get-ItemProperty -LiteralPath "$uninstRoot\$testName").UninstallString.Trim('"')
        $code = Run-Code $un "/S _?=$testRoot" 60
        Assert ($code -ne 0) "an uninstall of an exe that cannot be deleted fails (exit code $code), without hanging"
        Assert (Test-Path -LiteralPath "$uninstRoot\$testName") "the failed uninstall kept the Installed-apps entry"
        Assert ((Test-Path -LiteralPath $lockedExe) -and (Test-Path -LiteralPath $un)) "the failed uninstall kept the exe and the uninstaller"
    }
    finally {
        & icacls $testRoot /remove:d $user | Out-Null
        & icacls $lockedExe /remove:d $user | Out-Null
    }

    # A failed install with a runnable exe: the uninstaller cannot be written. The install stops
    # before it touches the exe, and /R starts the app that was there again.
    $oldUn = (Get-ItemProperty -LiteralPath "$uninstRoot\$testName").UninstallString.Trim('"')
    & icacls $oldUn /deny "${user}:(WD,AD,D)" | Out-Null
    try {
        Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
        $code = Run-Code $v4 "/P /UPDATE /R /ARGS /c echo restarted> `"$marker`"" 60
        Assert ($code -ne 0) "an update that cannot write its uninstaller fails (exit code $code), without hanging"
        Assert ((& $stampBefore) -eq $before) "the old exe is intact (same size and time)"
        Assert ((Get-ItemProperty -LiteralPath "$uninstRoot\$testName").DisplayVersion -eq "9.2.0-rc.1") "the failed update left the recorded version alone"
        Assert (Wait-Until { Test-Path -LiteralPath $marker }) "/R started the old app again after the failed install"
    }
    finally { & icacls $oldUn /remove:d $user 2>&1 | Out-Null }
    # NSIS had already removed the old uninstaller when it failed to write the new one: put an
    # install back (the same version again), so the uninstall below has something to run.
    Run $v3 "/P /UPDATE"
    Assert (Test-Path -LiteralPath $oldUn) "a repeated update restored the uninstaller"

    $installedExe = Join-Path $testRoot "traybay.exe"
    $before = & $stampBefore
    $recorded = { (Get-ItemProperty -LiteralPath "$uninstRoot\$testName").DisplayVersion }
    $versionBefore = & $recorded

    # The old exe cannot be set aside: a folder stands where traybay.exe.old has to go (the install
    # cannot delete a folder with that name, and a rename onto it fails). The install must leave
    # the old exe in place and recorded, fail with exit code 2, and /R must start that exe again.
    $blocker = Join-Path $testRoot "traybay.exe.old"
    New-Item -ItemType Directory -Path $blocker | Out-Null
    Set-Content -LiteralPath (Join-Path $blocker "keep.txt") -Value "x"
    try {
        Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
        $code = Run-Code $v4 "/P /UPDATE /R /ARGS /c echo restarted> `"$marker`"" 60
        Assert ($code -ne 0) "an update that cannot rename the old exe aside fails (exit code $code), without hanging"
        Assert ((& $stampBefore) -eq $before) "the old exe is still there and unchanged"
        Assert ((& $recorded) -eq $versionBefore) "the failed update left the recorded version alone"
        Assert (Wait-Until { Test-Path -LiteralPath $marker }) "/R started the old exe again"
        Assert (-not (Test-Path -LiteralPath "$installedExe.new")) "the half-written traybay.exe.new was removed"
    }
    finally { Remove-Item -LiteralPath $blocker -Recurse -Force -ErrorAction SilentlyContinue }

    # A held traybay.exe.new (nothing the Restart Manager looks at): the probe fails the install at
    # once instead of NSIS's own Abort/Retry/Ignore box waiting for a click.
    $held = [IO.File]::Open("$installedExe.new", 'Create', 'ReadWrite', 'None')
    try {
        $code = Run-Code $v4 "/P /UPDATE" 60
        Assert ($code -ne 0) "an update with traybay.exe.new held fails (exit code $code), without hanging"
        Assert ((& $stampBefore) -eq $before) "the old exe is unchanged"
        Assert ((& $recorded) -eq $versionBefore) "the failed update left the recorded version alone"
    }
    finally { $held.Dispose(); Remove-Item -LiteralPath "$installedExe.new" -Force -ErrorAction SilentlyContinue }

    # An install that died between its renames: no exe, only traybay.exe.old. The next install puts it
    # back first, then updates normally (and leaves no .old behind).
    Move-Item -LiteralPath $installedExe -Destination "$installedExe.old"
    $code = Run-Code $v4 "/P /UPDATE" 60
    Assert ($code -eq 0) "an update over an exe that is only there as .old succeeds"
    Assert ((Test-Path -LiteralPath $installedExe) -and -not (Test-Path -LiteralPath "$installedExe.old")) "the exe is back and no .old is left"
    Assert ((& $recorded) -eq "9.3.0") "the update was recorded"

    # Close what the update started, then uninstall: the host's folder must survive.
    Get-Process | Where-Object { $_.Path -eq (Join-Path $testRoot "traybay.exe") } | Stop-Process -Force
    Uninstall $testName
    Assert (-not (Test-Path -LiteralPath "$uninstRoot\$testName")) "the uninstaller removed the Installed-apps entry"
    Assert (-not (Test-Path -LiteralPath $desk)) "the uninstaller removed the desktop shortcut"
    Assert (-not (Test-Path -LiteralPath (Join-Path $testRoot "traybay.exe"))) "the uninstaller removed the exe"
    Assert (-not (Get-ItemProperty -LiteralPath $runKey -ErrorAction SilentlyContinue).$testName) "the uninstaller removed the sign-in entry"
    if ($checkHost) { Assert (Test-Path -LiteralPath (Join-Path $hostData "keep.txt")) "the uninstaller kept %LOCALAPPDATA%\Traybay" }
    Assert (-not $decoy.HasExited) "the uninstaller left the other folder's traybay.exe running"
}
finally {
    foreach ($p in @($mine, $decoy, $other)) { if ($p -and -not $p.HasExited) { $p.Kill() } }
    if ($checkHost) { Remove-Item -LiteralPath (Join-Path $hostData "keep.txt") -Force -ErrorAction SilentlyContinue }
    if ($createdHostData) { Remove-Item -LiteralPath $hostData -Force -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $desk -Force -ErrorAction SilentlyContinue
    # The publisher key stays after an ordinary uninstall (as Tauri's does); the test's own goes here.
    Remove-Item -LiteralPath "HKCU:\Software\n8builds.dev\$testName" -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath "$uninstRoot\$testName") { try { Uninstall $testName } catch { Write-Warning $_ } }
}
Write-Host "all installer checks passed"
# A failed check threw above. Without this, the exit code would be the last native command's
# (icacls on a file that was already gone), which says nothing about the checks.
exit 0
