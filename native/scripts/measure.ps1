# Measures the native shell's memory (docs/DECISIONS.md, D33), modelled on
# Pulse's scripts/measure.ps1. It takes no input and never takes the focus:
# no keys, no clicks, no clipboard. Every start gets an Traybay home of its
# own under -Out (TRAYBAY_HOME), so an installed Traybay, its settings, its
# sign-in entry and its single-instance lock are never touched. The hosted
# app is the conformance kit's fake module. The window is opened with
# `--show` and closed with `--hide`, shown without activation
# (TRAYBAY_NO_ACTIVATE), and is on screen only for the open samples. A run
# fails if the foreground window changes at any point. The script stops only
# processes it started, known by id, path and start time.
#
# For each run it records the tray process's private working set (Task
# Manager's Memory column) and private bytes, its loaded modules and its
# top-level windows at four points: closed (after the start-up trim), window
# open, hidden 5 s (before the drop) and after the drop (or keep) and trim;
# then after each of -Cycles more opens and closes.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File native\scripts\measure.ps1 `
#     -Native native\target\release\traybay.exe -Fake target\release\traybay-fake-module.exe -Out C:\path\to\out
#   Add -Extra <exe> to measure a second build (for example one renderer only)
#   with its own default renderer.
param(
  [Parameter(Mandatory)] [string]$Native,
  [Parameter(Mandatory)] [string]$Fake,
  [Parameter(Mandatory)] [string]$Out,
  [string]$Extra = "",
  [int]$Cycles = 4,
  [int]$LimitSeconds = 1800
)
$ErrorActionPreference = "Stop"
$native = (Resolve-Path $Native).Path
$fakeExe = (Resolve-Path $Fake).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$out = (Resolve-Path $Out).Path
$started = Get-Date
$report = [ordered]@{ native = $native; startedAt = $started.ToString("s"); machine = $null; baseline = $null; runs = @(); errors = @() }

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text; using System.Collections.Generic;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int n);
  public static List<string[]> Windows(uint pid) {
    var list = new List<string[]>();
    EnumWindows((h, p) => {
      uint q; GetWindowThreadProcessId(h, out q);
      if (q == pid) {
        var s = new StringBuilder(256); GetWindowText(h, s, 256);
        var c = new StringBuilder(256); GetClassName(h, c, 256);
        list.Add(new string[] { h.ToInt64().ToString(), s.ToString(), IsWindowVisible(h) ? "1" : "0", c.ToString() });
      }
      return true;
    }, IntPtr.Zero);
    return list;
  }
}
"@
[void][W]::SetProcessDPIAware()

# Write-Host, not the output stream: a function's output is its return value.
function Log($text) { $line = "{0:HH:mm:ss} {1}" -f (Get-Date), $text; Write-Host $line; Add-Content (Join-Path $out "measure.log") $line }
trap { Log "stopped: $($_.Exception.ToString())"; Log $_.ScriptStackTrace; break }
function Check-Time { if (((Get-Date) - $started).TotalSeconds -gt $LimitSeconds) { throw "over the time limit of $LimitSeconds s" } }
function Wait-Until($what, [scriptblock]$test, [int]$seconds) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) { Check-Time; $v = & $test; if ($v) { return $v }; Start-Sleep -Milliseconds 200 }
  throw "timed out waiting for $what"
}
function Wait-Since([datetime]$since, [double]$seconds) {
  $left = $seconds - ((Get-Date) - $since).TotalSeconds
  if ($left -gt 0) { Check-Time; Start-Sleep -Milliseconds ([int]($left * 1000)) }
}

# ----- the machine, before anything starts -----
function Machine {
  $cpu = (Get-Counter "\Processor(_Total)\% Processor Time" -SampleInterval 1 -MaxSamples 3).CounterSamples | Measure-Object CookedValue -Average
  $os = Get-CimInstance Win32_OperatingSystem
  return [ordered]@{ cpuPercent = [math]::Round($cpu.Average, 1); freeGb = [math]::Round($os.FreePhysicalMemory / 1MB, 1); totalGb = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1); at = (Get-Date).ToString("s") }
}

# ----- one process's memory: Task Manager's Memory column and private bytes -----
function Private-WorkingSet([int]$id, [string]$name) {
  for ($try = 0; $try -lt 5; $try++) {
    try { return (Get-Counter -Counter "\Process V2($name`:$id)\Working Set - Private" -ErrorAction Stop).CounterSamples[0].CookedValue } catch { Start-Sleep -Milliseconds 300 }
  }
  return $null
}
# The processor time (user and kernel) a process takes over some seconds.
function Processor-Time([int]$id, [int]$seconds) {
  $before = (Get-Process -Id $id).TotalProcessorTime
  $t0 = Get-Date
  Start-Sleep -Seconds $seconds
  $after = (Get-Process -Id $id).TotalProcessorTime
  return [ordered]@{ ms = [math]::Round(($after - $before).TotalMilliseconds, 1); seconds = [math]::Round(((Get-Date) - $t0).TotalSeconds, 1) }
}
function Sample([int]$id, [int]$count = 3) {
  $p = Get-Process -Id $id
  $name = $p.ProcessName
  $ws = @(); $pb = @()
  for ($i = 0; $i -lt $count; $i++) {
    if ($i -gt 0) { Start-Sleep -Milliseconds 700 }
    $v = Private-WorkingSet $id $name; if ($null -ne $v) { $ws += $v }
    $p.Refresh(); $pb += $p.PrivateMemorySize64
  }
  $mods = @($p.Modules | ForEach-Object { $_.ModuleName })
  $wins = [W]::Windows([uint32]$id)
  $median = { param($xs) $s = @($xs | Sort-Object); if ($s.Count -eq 0) { $null } else { $s[[int][math]::Floor(($s.Count - 1) / 2)] } }
  return [ordered]@{
    privateWorkingSetMb = [math]::Round((& $median $ws) / 1MB, 2)
    privateBytesMb = [math]::Round((& $median $pb) / 1MB, 2)
    workingSetMb = [math]::Round($p.WorkingSet64 / 1MB, 2)
    modules = $mods.Count
    gpuModules = @($mods | Where-Object { $_ -match '^(d3d|dxgi|dxcore|opengl|amd|atig|nvoglv|nvd3d|ig[0-9a-z]+icd|vulkan)' })
    topLevelWindows = $wins.Count
    visibleWindows = @($wins | Where-Object { $_[2] -eq "1" }).Count
    windows = @($wins | ForEach-Object { "$($_[3]) '$($_[1])' visible=$($_[2])" })
    moduleList = $mods
  }
}

# ----- the hosted app: one fake module, file status -----
$appDir = Join-Path $out "apps\fake"
New-Item -ItemType Directory -Force $appDir | Out-Null
$appExe = Join-Path $appDir "app.exe"
Copy-Item -Force $fakeExe $appExe
function New-Home([string]$tag) {
  $h = Join-Path $out "home-$tag"
  if (Test-Path $h) { Remove-Item -Recurse -Force $h }
  New-Item -ItemType Directory -Force (Join-Path $h "modules") | Out-Null
  $m = [ordered]@{
    contract = 3; id = "fake"; name = "Fake App"; version = "1.0.0"; installDir = $appDir
    status = @{ type = "file"; intervalSeconds = 1 }
    run = @{ program = "app.exe"; args = @("--id", "fake", "--status", "file", "--interval-seconds", "1", "--exit-after-seconds", "$LimitSeconds"); stop = @{ type = "terminate"; graceSeconds = 5 } }
    autoStartDefault = $true
  }
  [IO.File]::WriteAllText((Join-Path $h "modules\fake.json"), ($m | ConvertTo-Json -Depth 6), (New-Object Text.UTF8Encoding $false))
  return $h
}
# The fake app's copies: only processes of the exe this script copied into
# -Out, started since this script did.
function Stop-Fakes {
  Get-Process -ErrorAction SilentlyContinue | Where-Object { try { $_.Path -eq $appExe -and $_.StartTime -ge $started } catch { $false } } | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
}

# Only the long-lived trays this script started, each by id, path and start
# time: Windows reuses process ids, so an id alone could name someone else's
# program by the time the script stops it.
$trays = New-Object System.Collections.Generic.List[object]
function Same-Process($known) {
  $p = Get-Process -Id $known.id -ErrorAction SilentlyContinue
  if (-not $p) { return $null }
  try { if ($p.Path -eq $known.path -and $p.StartTime -eq $known.start) { return $p } } catch {}
  return $null
}
function Stop-Known($known) {
  $p = Same-Process $known
  if ($p) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
}
function Start-Exe([string]$exe, [string]$home8, [hashtable]$envVars, [string[]]$arguments) {
  $env:TRAYBAY_HOME = $home8; $env:TRAYBAY_NO_ACTIVATE = "1"
  foreach ($k in $envVars.Keys) { Set-Item "env:$k" $envVars[$k] }
  try {
    if ($arguments.Count) { $p = Start-Process $exe -ArgumentList $arguments -PassThru } else { $p = Start-Process $exe -PassThru }
  } finally {
    foreach ($k in @("TRAYBAY_HOME", "TRAYBAY_NO_ACTIVATE") + @($envVars.Keys)) { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
  }
  return [pscustomobject]@{ id = $p.Id; path = $p.Path; start = $p.StartTime; process = $p }
}
# The tray: tracked until it has exited.
function Start-Tray([string]$exe, [string]$home8, [hashtable]$envVars) {
  $known = Start-Exe $exe $home8 $envVars @()
  $trays.Add($known)
  return $known
}
# A short-lived copy (`--show`, `--hide`, `--exit`): it passes its request
# on and ends. Waited for here and never tracked; stopped now only if it is
# still the very process this call started.
function Invoke-Copy([string]$exe, [string]$home8, [hashtable]$envVars, [string]$argument) {
  $known = Start-Exe $exe $home8 $envVars @($argument)
  try { Wait-Process -Id $known.id -Timeout 20 -ErrorAction Stop } catch {
    Log "  the $argument copy did not end; stopped"
    Stop-Known $known
  }
}

# The foreground window must never change while a run measures: the window
# is shown without activation and nothing here clicks or types.
function Assert-Foreground($expected, [string]$when) {
  $now = [W]::GetForegroundWindow()
  if ($now -ne $expected) { throw "the foreground window changed $when (was $expected, now $now)" }
}
function Status([string]$home8) { try { Get-Content -Raw (Join-Path $home8 "status.json") | ConvertFrom-Json } catch { $null } }
function Hub-Window([int]$id) { [W]::Windows([uint32]$id) | Where-Object { $_[1] -eq "Traybay" } | Select-Object -First 1 }
function Picture([string]$handle, [string]$file) {
  $h = [IntPtr]::new([int64]$handle)
  $r = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$r)
  $w = $r.R - $r.L; $hh = $r.B - $r.T
  if ($w -le 0 -or $hh -le 0) { return $null }
  $bmp = New-Object Drawing.Bitmap $w, $hh
  $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
  [void][W]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose()
  $bmp.Save($file, [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  $frame = New-Object W+RECT; [void][W]::DwmGetWindowAttribute($h, 9, [ref]$frame, 16)
  return [ordered]@{ rect = @($r.L, $r.T, $w, $hh); visibleFrame = @($frame.L, $frame.T, ($frame.R - $frame.L), ($frame.B - $frame.T)); exStyle = ('0x{0:X8}' -f [W]::GetWindowLongPtrW($h, -20).ToInt64()) }
}

function Measure-Run([string]$exe, [string]$tag, [hashtable]$envVars) {
  Log "run $tag ($($envVars | ConvertTo-Json -Compress))"
  $home8 = New-Home $tag
  $run = [ordered]@{ tag = $tag; env = $envVars; exe = $exe; points = [ordered]@{} }
  $fg0 = [W]::GetForegroundWindow()
  $tray = Start-Tray $exe $home8 $envVars
  $p = $tray.process
  $t0 = Get-Date
  Assert-Foreground $fg0 "when the tray started"
  Wait-Until "the status file" { $s = Status $home8; $s -and $s.tray.pid -eq $p.Id } 60 | Out-Null
  Wait-Until "the fake app running" { $s = Status $home8; $s -and @($s.apps | Where-Object { $_.id -eq "fake" -and $_.running }).Count -eq 1 } 60 | Out-Null
  # The start-up trim runs 30 s after start.
  Wait-Since $t0 36
  $run.points.closed = Sample $p.Id
  Log "  closed: $($run.points.closed.privateWorkingSetMb) MB private WS, $($run.points.closed.privateBytesMb) MB private bytes, $($run.points.closed.modules) modules"

  Assert-Foreground $fg0 "while closed"
  $tShow = Get-Date
  Invoke-Copy $exe $home8 $envVars "--show"
  $win = Wait-Until "the window" { $w = Hub-Window $p.Id; if ($w -and $w[2] -eq "1") { $w } } 15
  $run.openMs = [int]((Get-Date) - $tShow).TotalMilliseconds
  Start-Sleep -Milliseconds 800
  $run.window = Picture $win[0] (Join-Path $out "window-$tag.png")
  $run.points.open = Sample $p.Id
  Assert-Foreground $fg0 "with the window open"
  Log "  open: $($run.points.open.privateWorkingSetMb) MB private WS, $($run.points.open.privateBytesMb) MB private bytes, $($run.points.open.modules) modules, window $($run.window.rect -join ',') style $($run.window.exStyle)"

  $tHide = Get-Date
  Invoke-Copy $exe $home8 $envVars "--hide"
  Wait-Until "the window hidden" { $w = Hub-Window $p.Id; -not $w -or $w[2] -eq "0" } 15 | Out-Null
  Assert-Foreground $fg0 "after hiding"
  Wait-Since $tHide 5
  $run.points.hidden = Sample $p.Id 2
  # The processor time the hidden app takes, before the drop: nothing of
  # the window may still run (a transition's timer, a redraw).
  $run.hiddenCpu = Processor-Time $p.Id 3
  Log "  hidden: $($run.points.hidden.privateWorkingSetMb) MB private WS, $($run.points.hidden.privateBytesMb) MB private bytes, windows $($run.points.hidden.topLevelWindows), $($run.hiddenCpu.ms) ms of processor time in $($run.hiddenCpu.seconds) s"
  # Dropped (or kept) at 10 s, trimmed 2 s after a drop or at once when kept.
  Wait-Since $tHide 16
  $run.points.retired = Sample $p.Id
  $run.retiredCpu = Processor-Time $p.Id 10
  Log "  after drop or keep and trim: $($run.points.retired.privateWorkingSetMb) MB private WS, $($run.points.retired.privateBytesMb) MB private bytes, windows $($run.points.retired.topLevelWindows), $($run.retiredCpu.ms) ms of processor time in $($run.retiredCpu.seconds) s"

  # More opens and closes: what each one leaves behind (a leak shows as
  # private bytes that keep growing). The window is on screen about 1 s each.
  $run.cycles = @()
  for ($c = 1; $c -le $Cycles; $c++) {
    Invoke-Copy $exe $home8 $envVars "--show"
    Wait-Until "the window" { $w = Hub-Window $p.Id; if ($w -and $w[2] -eq "1") { $w } } 15 | Out-Null
    Start-Sleep -Milliseconds 800
    Assert-Foreground $fg0 "with the window open (cycle $c)"
    $tHide = Get-Date
    Invoke-Copy $exe $home8 $envVars "--hide"
    Wait-Until "the window hidden" { $w = Hub-Window $p.Id; -not $w -or $w[2] -eq "0" } 15 | Out-Null
    Assert-Foreground $fg0 "after hiding (cycle $c)"
    Wait-Since $tHide 16
    $s = Sample $p.Id 2
    $run.cycles += [ordered]@{ cycle = $c; privateWorkingSetMb = $s.privateWorkingSetMb; privateBytesMb = $s.privateBytesMb; topLevelWindows = $s.topLevelWindows }
    Log "  cycle ${c}: $($s.privateWorkingSetMb) MB private WS, $($s.privateBytesMb) MB private bytes"
  }

  Invoke-Copy $exe $home8 $envVars "--exit"
  # Wait-Process fails for a process that has already gone, so only a tray
  # that still runs is waited for.
  if (Same-Process $tray) {
    try { Wait-Process -Id $tray.id -Timeout 20 -ErrorAction Stop } catch { if (Same-Process $tray) { Log "  did not exit; stopped"; Stop-Known $tray } }
  }
  [void]$trays.Remove($tray)
  Stop-Fakes
  # A file per UTC day: a run that passes midnight UTC has two.
  $logs = @(Get-ChildItem (Join-Path $home8 "logs") -Filter "traybay*.log" -ErrorAction SilentlyContinue | Sort-Object Name)
  if ($logs) { $run.logLines = @($logs | ForEach-Object { Get-Content -LiteralPath $_.FullName } | Where-Object { $_ -match "frame insets|opens at|created in|dropped|kept|started|exited|WARN|ERROR" } | ForEach-Object { [string]$_ }) }
  return $run
}

try {
  $report.machine = Machine
  Log "machine: CPU $($report.machine.cpuPercent)%, $($report.machine.freeGb) of $($report.machine.totalGb) GB free"
  # Today's tray, read only: the installed Traybay's own process, if it runs.
  # By its folder: the measured build is an traybay.exe too since the switch.
  $installed = Get-Process -Name traybay -ErrorAction SilentlyContinue | Where-Object { $_.Path -like (Join-Path $env:LOCALAPPDATA "Programs\Traybay\*") } | Select-Object -First 1
  if ($installed) {
    $report.baseline = [ordered]@{ pid = $installed.Id; path = $installed.Path; privateWorkingSetMb = [math]::Round((Private-WorkingSet $installed.Id "traybay") / 1MB, 2); privateBytesMb = [math]::Round($installed.PrivateMemorySize64 / 1MB, 2); modules = @($installed.Modules).Count }
    Log "installed traybay.exe now: $($report.baseline.privateWorkingSetMb) MB private WS, $($report.baseline.privateBytesMb) MB private bytes, $($report.baseline.modules) modules"
  }
  $runs = @(
    @{ tag = "drop-software"; env = @{ TRAYBAY_RENDERER = "software"; TRAYBAY_WINDOW = "drop" } },
    @{ tag = "drop-skia"; env = @{ TRAYBAY_RENDERER = "skia-software"; TRAYBAY_WINDOW = "drop" } },
    @{ tag = "keep-software"; env = @{ TRAYBAY_RENDERER = "software"; TRAYBAY_WINDOW = "keep" } },
    @{ tag = "keep-skia"; env = @{ TRAYBAY_RENDERER = "skia-software"; TRAYBAY_WINDOW = "keep" } }
  )
  foreach ($r in $runs) {
    try {
      $run = Measure-Run $native $r.tag $r.env
      # A build without the skia-software feature falls back to software, so
      # a "skia" run would re-measure software under the wrong label (D41).
      if ($r.env.TRAYBAY_RENDERER -eq "skia-software" -and -not (@($run.logLines) -match "skia-software renderer")) {
        $run.invalid = "this build lacks the skia-software feature (build with --features skia-software); the figures are software's"
        $report.errors += "$($r.tag): $($run.invalid)"
        Log "  WARNING: $($r.tag) is not a Skia run: $($run.invalid)"
      }
      $report.runs += $run
    } catch { $report.errors += "$($r.tag): $($_.Exception.Message)"; Log "  FAILED: $($_.Exception.Message)" }
  }
  if ($Extra) {
    $extraExe = (Resolve-Path $Extra).Path
    try { $report.runs += Measure-Run $extraExe "extra-drop" @{ TRAYBAY_WINDOW = "drop" } } catch { $report.errors += "extra: $($_.Exception.Message)"; Log "  FAILED: $($_.Exception.Message)" }
  }
  $report.machineAfter = Machine
} catch {
  $report.errors += $_.Exception.Message
  Log "FAILED: $($_.Exception.Message)"
} finally {
  # Only a tray this script started that still runs (a run that failed),
  # checked by path and start time, never by id alone.
  # ToArray, not @($trays): Windows PowerShell 5.1 fails to wrap an empty
  # generic List in @() ("Argument types do not match").
  foreach ($known in $trays.ToArray()) { Stop-Known $known }
  Stop-Fakes
  $report.finishedAt = (Get-Date).ToString("s")
  try {
    $report | ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 (Join-Path $out "report.json")
    Log "report: $(Join-Path $out 'report.json')"
  } catch {
    Log "report.json not written: $($_.Exception.ToString())"
    Log $_.ScriptStackTrace
    foreach ($k in @($report.Keys)) { try { $null = $report[$k] | ConvertTo-Json -Depth 8 } catch { Log "  part $k fails: $($_.Exception.Message)" } }
    throw
  }
}
