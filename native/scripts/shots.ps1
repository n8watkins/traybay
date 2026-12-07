# Takes tight screenshots of the native shell's window, one start per case.
# Modelled on Pulse's scripts/shots.ps1. It sends no keys, makes no clicks,
# never takes the focus (TRAYBAY_NO_ACTIVATE), never touches the clipboard and
# never captures the screen: the picture comes from PrintWindow on the window
# handle of the process it started, and a blank result is an error, not a
# reason to grab the screen. Every start gets a home of its own under -Out
# (TRAYBAY_HOME, so the installed Traybay's folder is never used) with three
# stand-in apps made from the conformance kit's fake module, so nothing
# personal is ever shown. It stops only what it started: the tray by its
# process id and the stand-in apps by where their exe is (inside -Out).
#
# -CasesFile is a JSON file: [{"name": "dark", "env": {"TRAYBAY_THEME": "dark"}}, ...]
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File native\scripts\shots.ps1 `
#     -Exe <native\target\release\traybay.exe> -Fake <traybay-fake-module.exe> -Icons spec\examples\icons `
#     -Out <folder inside the agent scratch folder> -CasesFile <cases.json>
param(
  [Parameter(Mandatory)] [string]$Exe,
  [Parameter(Mandatory)] [string]$Fake,
  [Parameter(Mandatory)] [string]$Icons,
  [Parameter(Mandatory)] [string]$Out,
  [Parameter(Mandatory)] [string]$CasesFile,
  [int]$SettleSeconds = 8
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$out = (Resolve-Path $Out).Path
$exe = (Resolve-Path $Exe).Path
$fakeExe = (Resolve-Path $Fake).Path
$icons = (Resolve-Path $Icons).Path
$copy = Join-Path $out "bin\traybay-shot-copy.exe"
New-Item -ItemType Directory -Force (Split-Path $copy) | Out-Null
Copy-Item $exe $copy -Force

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  public static string Title(IntPtr h) { var s = new StringBuilder(256); GetWindowText(h, s, 256); return s.ToString(); }
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, p) => { uint q; GetWindowThreadProcessId(h, out q); if (q == pid && IsWindowVisible(h)) { var s = new StringBuilder(256); GetWindowText(h, s, 256); if (s.ToString() == title) { found = h; return false; } } return true; }, IntPtr.Zero);
    return found;
  }
}
"@
[void][W]::SetProcessDPIAware()

function Blank($bmp) {
  $seen = @{}
  for ($y = 0; $y -lt $bmp.Height; $y += 3) { for ($x = 0; $x -lt $bmp.Width; $x += 3) { $seen[$bmp.GetPixel($x, $y).ToArgb()] = 1 } }
  return $seen.Count -lt 6
}
function Capture($h) {
  $r = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$r)
  $w = $r.R - $r.L; $hh = $r.B - $r.T
  # PrintWindow with the full-content flag first, then the plain and the
  # client-only flags; the first picture with content wins.
  foreach ($flag in 2, 0, 1, 3) {
    $bmp = New-Object Drawing.Bitmap $w, $hh
    $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
    [void][W]::PrintWindow($h, $dc, [uint32]$flag); $g.ReleaseHdc($dc); $g.Dispose()
    if (-not (Blank $bmp)) { $script:flagUsed = $flag; return $bmp }
    $bmp.Dispose()
  }
  $script:flagUsed = -1
  return (New-Object Drawing.Bitmap $w, $hh)
}
function Free-Port { $l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0); $l.Start(); $p = $l.LocalEndpoint.Port; $l.Stop(); $p }
function Utf8($path, $text) { [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding $false)) }
function Stop-Ours {
  Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith($out + "\", [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force -ErrorAction SilentlyContinue
}

# Sample apps: the contract's own example names, each run by the fake module.
$apps = @(
  @{ id = "voicedock"; name = "VoiceDock"; group = "Audio"; http = $true; icon = "voicedock.svg"; summary = "Kokoro voice ready" },
  @{ id = "n8hotkeys"; name = "Hotkeys"; group = "Keyboard"; http = $false; icon = "n8hotkeys.svg"; summary = "6 hotkeys registered" },
  @{ id = "leadscraper"; name = "Lead Scraper"; group = "Research"; http = $true; icon = "leadscraper.svg"; summary = "Idle, next run at 09:00" }
)

$caseList = Get-Content -Raw $CasesFile | ConvertFrom-Json
$fg0 = [W]::GetForegroundWindow()
$report = [ordered]@{ shots = [ordered]@{} }
$run = 0
foreach ($case in $caseList) {
  $run++
  $name = $case.name
  $home8 = Join-Path $out "home$run"
  New-Item -ItemType Directory -Force (Join-Path $home8 "modules") | Out-Null
  Utf8 (Join-Path $home8 "settings.json") '{ "schemaVersion": 1 }'
  foreach ($a in $apps) {
    $dir = Join-Path $home8 "apps\$($a.id)"
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item -Force $fakeExe (Join-Path $dir "app.exe")
    Copy-Item -Force (Join-Path $icons $a.icon) (Join-Path $dir "icon.svg")
    $args = @("--id", $a.id, "--interval-seconds", "1", "--exit-after-seconds", "300", "--summary", $a.summary)
    if ($a.http) {
      $port = Free-Port
      $status = @{ type = "http"; url = "http://127.0.0.1:$port/traybay/v3/status"; intervalSeconds = 1; timeoutMs = 1000 }
      $args = @("--status", "http", "--port", "$port") + $args
      $stop = @{ type = "http"; graceSeconds = 5 }
    } else {
      $status = @{ type = "file"; intervalSeconds = 1 }
      $args = @("--status", "file") + $args
      $stop = @{ type = "terminate"; graceSeconds = 5 }
    }
    $m = [ordered]@{ contract = 3; id = $a.id; name = $a.name; version = "1.0.0"; group = $a.group; icon = "icon.svg"; installDir = $dir; status = $status; run = @{ program = "app.exe"; args = $args; stop = $stop }; autoStartDefault = $true }
    Utf8 (Join-Path $home8 "modules\$($a.id).json") ($m | ConvertTo-Json -Depth 6)
  }
  $keys = @()
  foreach ($prop in $case.env.PSObject.Properties) { Set-Item "env:$($prop.Name)" ([string]$prop.Value); $keys += $prop.Name }
  $env:TRAYBAY_HOME = $home8
  $env:TRAYBAY_NO_ACTIVATE = "1"
  $proc = $null
  try {
    $proc = Start-Process $copy -ArgumentList "--show" -PassThru
  } finally {
    foreach ($k in $keys + @("TRAYBAY_HOME", "TRAYBAY_NO_ACTIVATE")) { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
  }
  try {
    $h = [IntPtr]::Zero
    $end = (Get-Date).AddSeconds(45)
    while ((Get-Date) -lt $end -and $h -eq [IntPtr]::Zero) {
      $h = [W]::Find([uint32]$proc.Id, "Traybay")
      if ($h -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 200 }
    }
    if ($h -eq [IntPtr]::Zero) { Write-Output "no window for $name"; continue }
    # Wait until every sample app runs and reports ready, then let it settle.
    $end = (Get-Date).AddSeconds(40)
    while ((Get-Date) -lt $end) {
      $sf = Join-Path $home8 "status.json"
      if (Test-Path $sf) {
        try {
          $s = Get-Content -Raw $sf | ConvertFrom-Json
          if (@($s.apps | Where-Object { $_.running -and $_.state -eq "ready" }).Count -ge $apps.Count) { break }
        } catch {}
      }
      Start-Sleep -Milliseconds 500
    }
    Start-Sleep -Seconds $SettleSeconds
    $fgNow = [W]::GetForegroundWindow()
    if ($fgNow -ne $fg0) { Write-Output "note: the foreground window is now '$([W]::Title($fgNow))' (was '$([W]::Title($fg0))')" }
    $bmp = Capture $h
    if (Blank $bmp) { throw "the picture of '$name' is blank; not falling back to a screen grab" }
    $png = Join-Path $out "$name.png"
    $bmp.Save($png, [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    $r = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$r)
    $report.shots[$name] = [ordered]@{ png = $png; sizePx = "$($r.R - $r.L)x$($r.B - $r.T)"; dpi = [W]::GetDpiForWindow($h) }
    Write-Output "$name $($report.shots[$name].sizePx) dpi $($report.shots[$name].dpi)"
  } finally {
    if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
    Stop-Ours
  }
}
$report.foregroundUnchanged = ([W]::GetForegroundWindow() -eq $fg0)
$report | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $out "shots.json")
