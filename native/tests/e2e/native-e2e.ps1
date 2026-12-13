# The native shell (traybay.exe) end to end on Windows, driven through UI
# Automation, the way a screen reader or a person reaches it: the release exe
# starts in a home of its own with two stand-in apps (the conformance kit's
# fake module), the window opens from the tray icon, every view is walked, an
# app is started and stopped from its row, a setting is toggled, the window
# closes when it loses the focus and the exe exits cleanly.
#
# Never touches the installed Traybay: the exe runs from a copy under -Work,
# named to a home under -Work by TRAYBAY_HOME (a home of its own never touches
# the real folder or the sign-in entry), and the run checks afterwards that
# the real folder and the sign-in entry are as they were.
#
#   powershell -File native\tests\e2e\native-e2e.ps1 -Tray <traybay.exe> `
#     -Fake <traybay-fake-module.exe> -Out e2e-shots -Activate -TrayClick
#
# -Activate   the window takes the focus when it opens, as for a user: needed
#             for the focus-loss check. Leave it off on a PC someone is
#             using (the exe then runs with TRAYBAY_NO_ACTIVATE and the
#             focus-loss check is skipped).
# -TrayClick  open the window by clicking the tray icon (it opens the
#             overflow flyout, which takes the focus): a CI runner only
#             (CI=true), or with -AllowTrayClickOffCi, and never while another
#             Traybay is running.
# -SelfTest   fails on purpose after the window opened, to prove that a red
#             run still writes the report, the pictures and the exit code.
#
# Writes to -Out: one picture and one accessibility-tree dump per view,
# e2e.log and report.json. Every wait is bounded. A failed step stops the run
# with a nonzero exit code after the report is written.
param(
  [Parameter(Mandatory)] [string]$Tray,
  [Parameter(Mandatory)] [string]$Fake,
  [string]$Icons = "",
  [string]$Out = "e2e-shots",
  [string]$Work = (Join-Path ([IO.Path]::GetTempPath()) "traybay-native-e2e"),
  [switch]$Activate,
  [switch]$TrayClick,
  [switch]$AllowTrayClickOffCi,
  [switch]$SelfTest,
  [int]$LimitSeconds = 600
)
$ErrorActionPreference = "Stop"

# ---- what the script may touch ---------------------------------------------
# -Tray and -Work must sit inside the temp folder, the CI workspace or the
# agent scratch folder, and -Work must be a folder of its own below one of
# them: a mistaken -Work (a drive, a home folder) is refused, as this script
# deletes things in it.
function Full($p) { [IO.Path]::GetFullPath($p).TrimEnd('\') }
function Inside($path, $folder) { (Full $path).StartsWith((Full $folder) + "\", [StringComparison]::OrdinalIgnoreCase) }
$allowed = @([IO.Path]::GetTempPath(), $env:RUNNER_TEMP, $env:GITHUB_WORKSPACE, $(if ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA "agent-scratch" })) | Where-Object { $_ }
function Allowed($path) { foreach ($a in $allowed) { if (Inside $path $a) { return $true } }; $false }
$Work = Full $Work
if (-not (Allowed $Work)) { throw "-Work '$Work' is outside the temp folder, the workspace and the scratch folder" }
if ((Full $Work) -ieq (Full $env:USERPROFILE) -or (Split-Path -Parent $Work) -eq "" -or $Work.Length -lt 12) { throw "-Work '$Work' is not a folder of its own" }
$trayOriginal = (Resolve-Path $Tray).Path
if (-not (Allowed $trayOriginal)) { throw "-Tray '$trayOriginal' is outside the temp folder, the workspace and the scratch folder" }
$fakeExe = (Resolve-Path $Fake).Path
if (-not $Icons) { $Icons = Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) "..\..\..\spec\examples\icons" }
$icons = (Resolve-Path $Icons).Path
if ($TrayClick -and $env:CI -ne "true" -and -not $AllowTrayClickOffCi) { throw "-TrayClick opens the taskbar's flyout and takes the focus: it runs on CI only (or with -AllowTrayClickOffCi)" }

New-Item -ItemType Directory -Force $Work, $Out | Out-Null
$out = (Resolve-Path $Out).Path
# A run starts from an empty -Out (only what this script writes).
foreach ($f in "e2e.log", "report.json") { Remove-Item (Join-Path $out $f) -ErrorAction SilentlyContinue }
Get-ChildItem $out -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*.png" -or $_.Name -like "tree-*.txt" } | Remove-Item -ErrorAction SilentlyContinue
if (Test-Path (Join-Path $out "logs")) { Remove-Item -Recurse (Join-Path $out "logs") }
$root = Join-Path $Work "run"
$home8 = Join-Path $root "home"
$started = Get-Date
$report = [ordered]@{ steps = [ordered]@{}; notes = @() }

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int n);
  // The wheel over a point of the window (client pixels), posted to the
  // window itself: nothing moves the real mouse or takes the focus.
  public static void Wheel(IntPtr h, int x, int y, int notches) {
    PostMessage(h, 0x0200, IntPtr.Zero, (IntPtr)((y << 16) | (x & 0xFFFF)));
    // WM_MOUSEWHEEL wants the screen position in lParam.
    RECT r; GetWindowRect(h, out r);
    int sx = r.L + x, sy = r.T + y;
    PostMessage(h, 0x020A, (IntPtr)(((-120 * notches) << 16)), (IntPtr)((sy << 16) | (sx & 0xFFFF)));
  }
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, p) => { uint q; GetWindowThreadProcessId(h, out q); if (q == pid) { var s = new StringBuilder(256); GetWindowText(h, s, 256); if (s.ToString() == title) { found = h; return false; } } return true; }, IntPtr.Zero);
    return found;
  }
}
"@

function Log($text) { $line = "{0:HH:mm:ss} {1}" -f (Get-Date), $text; Write-Output $line; Add-Content (Join-Path $out "e2e.log") $line }
function Check-Time { if (((Get-Date) - $started).TotalSeconds -gt $LimitSeconds) { throw "over the time limit" } }
function Wait-Until($what, [scriptblock]$test, [int]$seconds = 20) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) { Check-Time; $v = & $test; if ($v) { return $v }; Start-Sleep -Milliseconds 200 }
  throw "timed out waiting for $what"
}
function Step($name, [scriptblock]$body) {
  Log "STEP $name"
  & $body
  $report.steps[$name] = "ok"
  Log "ok   $name"
}

# ---- processes ---------------------------------------------------------------
# Processes of this run: those whose exe is a file inside -Work (exact folder
# match, not a prefix of a sibling folder's name).
function Own-Processes { Get-Process | Where-Object { $_.Path -and (Inside $_.Path $Work) } }
function Other-Trays {
  # Any other Traybay (the installed one, a native build) on this PC.
  Get-Process | Where-Object { $_.Name -like "traybay*" -and -not ($_.Path -and (Inside $_.Path $Work)) }
}

# ---- the home: two stand-in apps ----------------------------------------
# Files the exe rewrites are read again when a read meets a half-written one.
function Read-Json($path) {
  for ($i = 0; $i -lt 5; $i++) {
    try { return (Get-Content -Raw $path -ErrorAction Stop | ConvertFrom-Json) } catch { Start-Sleep -Milliseconds 100 }
  }
  $null
}
function Status { Read-Json (Join-Path $home8 "status.json") }
function Settings { Read-Json (Join-Path $home8 "settings.json") }
function App-Status($id) { $s = Status; if ($s) { $s.apps | Where-Object { $_.id -eq $id } } }

function Free-Port { $l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0); $l.Start(); $p = $l.LocalEndpoint.Port; $l.Stop(); $p }

function Install-StandIns {
  # Leftovers of an earlier run in this folder hold its files open.
  Own-Processes | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 500
  if (Test-Path $root) { Remove-Item -Recurse -Force $root }
  New-Item -ItemType Directory -Force (Join-Path $home8 "modules"), (Join-Path $Work "bin") | Out-Null
  # The exe runs from a copy inside -Work, so every process of this run is
  # found (and only those) by where its exe is.
  Copy-Item -Force $trayOriginal $script:tray
  # The second app starts unpinned, so the hub has a "more" line to All apps
  # (pinning is offered there only). No "notifications" key: the default is on.
  [IO.File]::WriteAllText((Join-Path $home8 "settings.json"), '{ "schemaVersion": 1, "apps": { "faketwo": { "pinned": false } } }', (New-Object Text.UTF8Encoding $false))
  $apps = @(
    @{ id = "fakeone"; name = "Test app one"; group = "Test"; http = $true; icon = "voicedock.svg" },
    @{ id = "faketwo"; name = "Test app two"; group = "Test"; http = $false; icon = "n8hotkeys.svg" }
  )
  foreach ($a in $apps) {
    $dir = Join-Path $root "apps\$($a.id)"
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item -Force $fakeExe (Join-Path $dir "app.exe")
    Copy-Item -Force (Join-Path $icons $a.icon) (Join-Path $dir "icon.svg")
    $args = @("--id", $a.id, "--interval-seconds", "1", "--exit-after-seconds", "$LimitSeconds")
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
    $m = [ordered]@{ contract = 3; id = $a.id; name = $a.name; version = "1.0.0"; group = $a.group; icon = "icon.svg"; installDir = $dir; status = $status; run = @{ program = "app.exe"; args = $args; stop = $stop }; autoStartDefault = $false }
    [IO.File]::WriteAllText((Join-Path $home8 "modules\$($a.id).json"), ($m | ConvertTo-Json -Depth 6), (New-Object Text.UTF8Encoding $false))
  }
}

# What a run must leave alone: the installed Traybay's data folder and the
# sign-in entry. A fingerprint of both, before and after.
$realFolder = Join-Path $env:LOCALAPPDATA "Traybay"
function Real-Fingerprint {
  $files = if (Test-Path $realFolder) { Get-ChildItem $realFolder -Recurse -File -ErrorAction SilentlyContinue | Sort-Object FullName | ForEach-Object { "$($_.FullName)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)" } } else { @() }
  $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
  $entries = try { Get-ItemProperty $runKey -ErrorAction Stop | Get-Member -MemberType NoteProperty | Where-Object { $_.Name -like "Traybay*" } | ForEach-Object { "$($_.Name)=$((Get-ItemProperty $runKey).($_.Name))" } } catch { @() }
  [ordered]@{ folderExists = (Test-Path $realFolder); files = @($files); signIn = @($entries) }
}

# ---- UI Automation ---------------------------------------------------------
$UIA = [Windows.Automation.AutomationElement]
$Desc = [Windows.Automation.TreeScope]::Descendants
$Button = [Windows.Automation.ControlType]::Button
function Win-El($hwnd) { $UIA::FromHandle($hwnd) }

# The elements of the window whose name matches the regex. An element that
# went away while the tree was read (a view changing) is not there.
function Find-Els($win, [string]$pattern, [switch]$ButtonsOnly, [switch]$NotButtons) {
  $all = $win.FindAll($Desc, [Windows.Automation.Condition]::TrueCondition)
  foreach ($e in $all) {
    try {
      $n = $e.Current.Name
      if (-not $n -or $n -notmatch $pattern) { continue }
      $isButton = $e.Current.ControlType -eq $Button
    } catch { continue }
    if ($ButtonsOnly -and -not $isButton) { continue }
    if ($NotButtons -and $isButton) { continue }
    $e
  }
}
function Find-Button($win, [string]$pattern) { Find-Els $win $pattern -ButtonsOnly | Select-Object -First 1 }
function Wait-Button($win, [string]$pattern, [int]$seconds = 15) {
  Wait-Until "a button named /$pattern/" { try { Find-Button $win $pattern } catch { $null } } $seconds
}
# Scrolls the view down by wheel notches until a button named /pattern/ is in
# its tree (the tree holds what is in view only).
function Scroll-To-Button($win, [string]$pattern) {
  for ($i = 0; $i -lt 12; $i++) {
    $b = Find-Button $win $pattern
    if ($b) { return $b }
    [W]::Wheel((Window-Handle), 190, 200, 3)
    Start-Sleep -Milliseconds 300
  }
  throw "no button named /$pattern/ after scrolling"
}
# The same for anything named /pattern/, a button or not.
function Scroll-To($win, [string]$pattern) {
  for ($i = 0; $i -lt 12; $i++) {
    $e = Find-Els $win $pattern | Select-Object -First 1
    if ($e) { return $e }
    [W]::Wheel((Window-Handle), 190, 200, 3)
    Start-Sleep -Milliseconds 300
  }
  throw "nothing named /$pattern/ after scrolling"
}
function Press($e) {
  $p = $null; $label = try { $e.Current.Name } catch { "?" }
  if ($e.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$p)) {
    # A press that changes the view rebuilds the element it was sent to, and
    # UI Automation may then report an error for a press that worked: every
    # caller checks the effect itself.
    try { $p.Invoke() } catch { Log "note: pressing '$label' reported: $($_.Exception.Message)" }
    return
  }
  if ($e.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $p.Toggle(); return }
  # A row, a tile or the status pill: a button that opens a card in place
  # says whether it is open, and UI Automation then offers it as something
  # to expand or collapse, not to invoke. Only opening works this way:
  # Slint 1.19 has an expand action and no collapse action, and UI
  # Automation refuses Expand on what is open.
  if ($e.TryGetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$p)) {
    if ($p.Current.ExpandCollapseState -eq [Windows.Automation.ExpandCollapseState]::Expanded) { throw "'$label' is open: UI Automation cannot close it (close its card another way)" }
    try { $p.Expand() } catch { Log "note: pressing '$label' reported: $($_.Exception.Message)" }
    return
  }
  throw "'$label' cannot be pressed"
}
# The tree as text, for the artifact. Best effort: a failure here never hides
# the failure being reported.
function Dump-Tree($win, $name) {
  try {
    $lines = foreach ($e in $win.FindAll($Desc, [Windows.Automation.Condition]::TrueCondition)) {
      try {
        $pats = ($e.GetSupportedPatterns() | ForEach-Object { $_.ProgrammaticName.Replace("PatternIdentifiers.Pattern", "") }) -join ","
        "{0} | '{1}' | {2} | {3}" -f $e.Current.ControlType.ProgrammaticName.Replace("ControlType.", ""), $e.Current.Name, $pats, $e.Current.BoundingRectangle
      } catch { "(an element went away)" }
    }
    Set-Content (Join-Path $out "tree-$name.txt") $lines -Encoding utf8
  } catch { Log "note: the tree of '$name' could not be written: $($_.Exception.Message)" }
}
# A toggle's state by its name.
function Toggle-El($win, $name) {
  Find-Els $win "^$([regex]::Escape($name))$" -ButtonsOnly | Where-Object { $_.GetSupportedPatterns() -contains [Windows.Automation.TogglePattern]::Pattern } | Select-Object -First 1
}
function Toggle-State($win, $name) {
  try { (Toggle-El $win $name).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState } catch { $null }
}

# ---- the window ------------------------------------------------------------
function Bounds($h) { $r = New-Object W+RECT; [void][W]::DwmGetWindowAttribute($h, 9, [ref]$r, 16); $r }
function Blank($bmp) {
  $seen = @{}
  # A window with any text has many colors (anti-aliasing); one that was not
  # drawn yet has one or two.
  for ($y = 0; $y -lt $bmp.Height; $y += 3) { for ($x = 0; $x -lt $bmp.Width; $x += 3) { $seen[$bmp.GetPixel($x, $y).ToArgb()] = 1 } }
  $seen.Count -lt 6
}
function Shot($h, $name) {
  # What is on the screen where the window is (it is topmost), the first
  # frame after a change may not be drawn yet: look again.
  for ($try = 0; $try -lt 10; $try++) {
    $r = Bounds $h; $w = $r.R - $r.L; $hh = $r.B - $r.T
    $bmp = New-Object Drawing.Bitmap $w, $hh
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.L, $r.T, 0, 0, (New-Object Drawing.Size $w, $hh)); $g.Dispose()
    if ((-not (Blank $bmp)) -or $try -eq 9) { break }
    $bmp.Dispose(); Start-Sleep -Milliseconds 300
  }
  $blank = Blank $bmp
  $bmp.Save((Join-Path $out "$name.png"), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  if ($blank) { throw "the picture of '$name' is blank (window $($r.L),$($r.T) $($w)x$($hh), visible $([W]::IsWindowVisible($h)))" }
}
function Window-Handle { [W]::Find([uint32]$script:trayProc.Id, "Traybay") }
function Window-Visible { $h = Window-Handle; $h -ne [IntPtr]::Zero -and [W]::IsWindowVisible($h) }
function Wait-Window { Wait-Until "the window" { if (Window-Visible) { Window-Handle } } 20 }

# Opens the window as a user does: a click on the tray icon (in the overflow
# flyout when Windows put it there). Falls back to --show without -TrayClick.
function Shell-Child($class) {
  $UIA::RootElement.FindFirst([Windows.Automation.TreeScope]::Children, (New-Object Windows.Automation.PropertyCondition($UIA::ClassNameProperty, $class)))
}
function Tray-Icon-Click {
  $trayWnd = Shell-Child "Shell_TrayWnd"
  if (-not $trayWnd) { return $false }
  $icon = Find-Button $trayWnd "^Traybay"
  if (-not $icon) {
    $chevron = Find-Button $trayWnd "^Show Hidden Icons"
    if (-not $chevron) { return $false }
    Press $chevron
    # The flyout takes a moment to open: wait for it to hold the icon.
    $icon = try {
      Wait-Until "the overflow flyout to show the icon" {
        foreach ($cls in "TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow") {
          try { $fly = Shell-Child $cls; if ($fly) { $b = Find-Button $fly "^Traybay"; if ($b) { return $b } } } catch { }
        }
      } 10
    } catch { $null }
  }
  if (-not $icon) { return $false }
  Press $icon
  $true
}
function Open-Window {
  if ($TrayClick) {
    if (-not (Tray-Icon-Click)) {
      $trayWnd = Shell-Child "Shell_TrayWnd"
      if ($trayWnd) { Dump-Tree $trayWnd "taskbar" }
      throw "the tray icon was not found in the taskbar or its overflow"
    }
  } else {
    Start-Process $tray -ArgumentList "--show" -Wait
  }
  Wait-Window
}
function Close-Window {
  $h = Window-Handle
  if ($h -ne [IntPtr]::Zero -and [W]::IsWindowVisible($h)) { Press (Wait-Button (Win-El $h) "^Hide Traybay") }
  Wait-Until "the window to hide" { -not (Window-Visible) } 10 | Out-Null
}

# ---- the views -----------------------------------------------------------
# The titles are the only place the words are written: a page is told apart
# by its title (a text, not a button: the hub has a Settings button) and by
# something only it has. Every page but the hub has a Done button at its
# foot, which leaves it; the hub has the Settings button and no Done.
$Titles = @{
  hub = "Traybay"; settings = "Settings"; about = "About Traybay"; allApps = "All apps"; history = "Resource history"
}
$Unique = @{
  hub = "^Test app one, "; settings = "^Notifications$"
  about = "^Traybay \d"; allApps = "^In the main view$"; history = "^Range$"
}
# The pages left by going back: a Back arrow at the top left and no Hide
# button (an X at the top right reads as closing the window). The hub and
# Settings keep Hide; Settings leaves by its gear, drawn pressed in.
$BackArrow = @("about", "allApps", "history")
# An app's details and the status layer open in place on the hub: a group
# with a name, and something only it has. The hub stays the page.
$Group = [Windows.Automation.ControlType]::Group
$Cards = @{
  panel = @{ group = "Test app one"; unique = "^More$" }
  details = @{ group = "Status"; unique = "^Copy status$" }
}
function Card-Group($win, $key) {
  Find-Els $win "^$([regex]::Escape($Cards[$key].group))$" -NotButtons | Where-Object { try { $_.Current.ControlType -eq $Group } catch { $false } } | Select-Object -First 1
}
# The window keeps one height while pages and cards open inside it: the
# height the hub had when the window opened.
$script:windowHeight = $null
function Check-Height($what) {
  $r = Bounds (Window-Handle); $hh = $r.B - $r.T
  if ($null -eq $script:windowHeight) { $script:windowHeight = $hh; return }
  if ([Math]::Abs($hh - $script:windowHeight) -gt 1) { throw "the window is $hh px tall with $what, it was $($script:windowHeight) px on the hub" }
}
function Expect-Card($win, $key, $name) {
  Wait-Until "the $key card" { try { (Card-Group $win $key) -and (Is-Hub $win) } catch { $null } } 10 | Out-Null
  Scroll-To $win $Cards[$key].unique | Out-Null
  Check-Height "the $key card"
  Dump-Tree $win $name
  Shot (Window-Handle) $name
}
function Expect-No-Card($win, $key) {
  Wait-Until "the $key card to close" { try { -not (Card-Group $win $key) -and (Is-Hub $win) } catch { $null } } 10 | Out-Null
  Check-Height "the $key card closed"
}
# The hub: its gear, no Done, and its title (a row may be scrolled out of
# view under a card, and the tree holds what is in view only).
function Is-Hub($win) {
  (Find-Button $win "^Settings$") -and -not (Find-Button $win "^Done$") -and (Find-Els $win "^Traybay$" -NotButtons)
}
function Wait-Hub($win) { Wait-Until "the hub" { try { Is-Hub $win } catch { $null } } 10 | Out-Null }
function Expect-View($win, $key, $name) {
  $title = $Titles[$key]
  Wait-Until "the $key view" {
    try {
      $isHub = $key -eq "hub"
      $arrow = $BackArrow -contains $key
      (Find-Els $win "^$([regex]::Escape($title))$" -NotButtons) -and (Find-Els $win $Unique[$key]) -and
        ($isHub -eq [bool](Find-Button $win "^Settings$")) -and ($isHub -ne [bool](Find-Button $win "^Done$")) -and
        ($arrow -eq [bool](Find-Button $win "^Back$")) -and ($arrow -ne [bool](Find-Button $win "^Hide Traybay"))
    } catch { $null }
  } 10 | Out-Null
  Check-Height "the $key page"
  Dump-Tree $win $name
  Shot (Window-Handle) $name
}
function Back-To-Hub($win, $by = "^Done$") { Press (Wait-Button $win $by); Wait-Hub $win }

# ---- the run ---------------------------------------------------------------
$tray = Join-Path $Work "bin\traybay.exe"
$trayProc = $null
$watchdog = $null
$failed = $false
try {
  Log "START (limit $LimitSeconds s, activate=$([bool]$Activate), trayClick=$([bool]$TrayClick))"
  if ($TrayClick -and (Other-Trays)) { throw "another Traybay is running on this PC: -TrayClick needs the tray to itself" }
  # A watchdog outside this script ends the run's processes if it hangs
  # (paths and times as arguments, nothing built into its code).
  $watchdog = Start-Process powershell -WindowStyle Hidden -PassThru -ArgumentList "-NoProfile", "-Command", "& { param(`$s, `$w) Start-Sleep `$s; Get-Process | Where-Object { `$_.Path -and `$_.Path.StartsWith(`$w + '\', 'OrdinalIgnoreCase') } | Stop-Process -Force }", ($LimitSeconds + 60), "`"$Work`""
  $realBefore = Real-Fingerprint
  $strayBefore = [bool](Other-Trays)
  Install-StandIns

  Step "starts in a test home" {
    $env:TRAYBAY_HOME = $home8
    if ($Activate) { Remove-Item env:TRAYBAY_NO_ACTIVATE -ErrorAction SilentlyContinue } else { $env:TRAYBAY_NO_ACTIVATE = "1" }
    $script:trayProc = Start-Process $tray -PassThru
    Wait-Until "both apps in the status file" { $s = Status; $s -and $s.apps.Count -ge 2 } 40 | Out-Null
    foreach ($id in "fakeone", "faketwo") { if ((App-Status $id).running) { throw "$id runs before it was started" } }
    if ($trayProc.HasExited) { throw "the exe exited" }
  }

  Step "the window opens from the tray icon" {
    $h = Open-Window
    $win = Win-El $h
    Wait-Hub $win
    Wait-Button $win "more" | Out-Null
    Expect-View $win "hub" "hub"
    $report.hub = @{ title = $Titles.hub; viaTrayIcon = [bool]$TrayClick }
    if ($SelfTest) { throw "self test: failing on purpose" }
  }

  Step "an app starts and stops from its row" {
    $win = Win-El (Window-Handle)
    Press (Wait-Button $win "^Start Test app one$")
    Wait-Until "fakeone to run" { (App-Status "fakeone").running } 30 | Out-Null
    Wait-Button $win "^Stop Test app one$" | Out-Null
    Wait-Until "fakeone to report ready" { (App-Status "fakeone").state -eq "ready" } 30 | Out-Null
    Wait-Until "the summary to count it" { Find-Els $win "^1 of \d running" } 15 | Out-Null
    Shot (Window-Handle) "hub-running"
    Press (Find-Button $win "^Stop Test app one$")
    # A stop may ask for a second press to confirm.
    $stopped = $false
    for ($i = 0; $i -lt 20 -and -not $stopped; $i++) {
      Start-Sleep -Milliseconds 250
      $stopped = -not (App-Status "fakeone").running
    }
    if (-not $stopped) { $b = Find-Button $win "^Stop Test app one$"; if ($b) { Press $b } }
    Wait-Until "fakeone to stop" { -not (App-Status "fakeone").running } 30 | Out-Null
    Wait-Button $win "^Start Test app one$" | Out-Null
    $report.startStop = "fakeone started and stopped from its row, status.json agreed"
  }

  # UI Automation can open a card (Expand) but not close one: Slint 1.19 has
  # no collapse action, and Expand on an open card is refused. So the app's
  # card closes here by the status layer taking its place, and the layer by
  # its own Close button. A press on the open row or the pill, and Escape,
  # are tested in `native/src/view` and by real clicks in the web demo's
  # test.
  Step "an app's card opens under its row and unfolds" {
    $win = Win-El (Window-Handle)
    Press (Wait-Button $win "^Test app one, ")
    Expect-Card $win "panel" "panel"
    # More unfolds the rest of the card, with the app's switches.
    Press (Scroll-To-Button $win "^More$")
    Scroll-To $win "^In Traybay$" | Out-Null
    Check-Height "the card unfolded"
    Shot (Window-Handle) "panel-more"
  }

  Step "the pill opens the status layer, and History the history page" {
    $win = Win-El (Window-Handle)
    # The pill (it says the level) opens the status layer in the place of
    # the app's card: one thing open at a time.
    Press (Wait-Button $win "^(Idle|Healthy|Needs attention|Problem)")
    Expect-Card $win "details" "details"
    if (Card-Group $win "panel") { throw "the app's card still shows under the status layer" }
    Press (Wait-Button $win "^Close the status$")
    Expect-No-Card $win "details"
    # History, in the bottom bar, opens the Resource history page.
    Press (Wait-Button $win "^History$")
    Expect-View $win "history" "history"
    Press (Wait-Button $win "^7 days$")
    Wait-Until "the 7 days range to be on" { (Toggle-State $win "7 days") -eq [Windows.Automation.ToggleState]::On } 10 | Out-Null
    Shot (Window-Handle) "history-week"
    # The Back arrow beside the title leaves it, as Done does.
    Back-To-Hub $win "^Back$"
  }

  Step "Settings opens, a setting toggles and it goes back" {
    $win = Win-El (Window-Handle)
    Press (Wait-Button $win "^Settings$")
    Expect-View $win "settings" "settings"
    # The seeded file has no "notifications" key (the default is on): after a
    # press the file must say the opposite of the switch's first state, and
    # after the second press the same again.
    $before = Toggle-State $win "Notifications"
    if ($null -eq $before) { throw "no Notifications switch in Settings" }
    $wasOn = ($before -eq [Windows.Automation.ToggleState]::On)
    Press (Toggle-El $win "Notifications")
    Wait-Until "the switch to change" { $s = Toggle-State $win "Notifications"; $null -ne $s -and $s -ne $before } 10 | Out-Null
    Wait-Until "settings.json to say notifications is $(-not $wasOn)" { $s = Settings; $s -and ($s.notifications -is [bool]) -and ($s.notifications -eq (-not $wasOn)) } 10 | Out-Null
    $report.settings = "Notifications went from $wasOn to $(-not $wasOn) in the switch and in settings.json"
    Shot (Window-Handle) "settings-toggled"
    Press (Toggle-El $win "Notifications")
    Wait-Until "the switch to change back" { (Toggle-State $win "Notifications") -eq $before } 10 | Out-Null
    Wait-Until "settings.json to say notifications is $wasOn again" { $s = Settings; $s -and ($s.notifications -is [bool]) -and ($s.notifications -eq $wasOn) } 10 | Out-Null
    $report.settings += "; and back to $wasOn"
    # View: Compact, and the window glides to 85% of its height (it is the
    # one change of height the window makes); Normal, and it glides back.
    $full = $script:windowHeight
    Press (Scroll-To-Button $win "^Compact$")
    Wait-Until "settings.json to say compact" { $s = Settings; $s -and ($s.compact -eq $true) } 10 | Out-Null
    Wait-Until "the window at its Compact height" { $r = Bounds (Window-Handle); [Math]::Abs(($r.B - $r.T) - [Math]::Round($full * 0.85)) -le 1 } 10 | Out-Null
    Shot (Window-Handle) "settings-compact"
    Press (Scroll-To-Button $win "^Normal$")
    Wait-Until "settings.json to say Normal" { $s = Settings; $s -and ($s.compact -ne $true) } 10 | Out-Null
    Wait-Until "the window at its full height again" { $r = Bounds (Window-Handle); [Math]::Abs(($r.B - $r.T) - $full) -le 1 } 10 | Out-Null
    $report.settings += "; Compact took the window to 85% of its height and Normal back"
    # About, from the line at the bottom of Settings.
    Press (Scroll-To-Button $win "^Traybay( \d|$)")
    Expect-View $win "about" "about"
    # About's Back arrow returns to Settings, where it was opened.
    Press (Wait-Button $win "^Back$")
    Expect-View $win "settings" "settings-again"
    # The gear, drawn pressed in on Settings, leaves it.
    Press (Wait-Button $win "^Close Settings$")
    Wait-Hub $win
  }

  Step "All apps opens from the more line, pins an app and goes back" {
    $win = Win-El (Window-Handle)
    Press (Wait-Button $win "more")
    Expect-View $win "allApps" "all-apps"
    Press (Wait-Button $win "^Pin Test app two$")
    Wait-Button $win "^Unpin Test app two$" | Out-Null
    Wait-Until "the pin to be saved" { $s = Settings; $s -and ($s.apps.faketwo.pinned -eq $true) } 10 | Out-Null
    Shot (Window-Handle) "all-apps-pinned"
    Back-To-Hub $win
    # Pinned now: both apps are in the hub and the "more" line is gone.
    Wait-Button $win "^Test app two, " | Out-Null
    Wait-Until "the more line to go" { -not (Find-Button $win "more") } 10 | Out-Null
  }

  if ($Activate) {
    Step "the window closes when it loses the focus" {
      Close-Window
      Open-Window | Out-Null
      Wait-Until "the window to have the focus" { [W]::GetForegroundWindow() -eq (Window-Handle) } 10 | Out-Null
      # Another window takes the focus, as a click elsewhere does.
      $other = Start-Process notepad.exe -PassThru
      try {
        Wait-Until "the window to hide on losing the focus" { -not (Window-Visible) } 10 | Out-Null
        # It hid because the focus went elsewhere, not because it was closed
        # with the other window.
        $other.Refresh()
        if ($other.HasExited) { throw "the other window had gone before the check: the hide may not be a focus loss" }
        if ($trayProc.HasExited) { throw "the exe exited instead of hiding the window" }
      } finally { Stop-Process -Id $other.Id -Force -ErrorAction SilentlyContinue }
    }
  } else {
    $report.notes += "the focus-loss check needs -Activate (the window takes the focus): not run"
  }

  Step "it exits cleanly" {
    # Exit with the window open. It is opened with --show, not another click
    # on the icon: a click right after the window hid on losing the focus
    # reads as the click that closes it, as for a user.
    if (-not (Window-Visible)) { Start-Process $tray -ArgumentList "--show" -Wait; Wait-Window | Out-Null }
    Start-Process $tray -ArgumentList "--exit" -Wait
    if (-not $trayProc.WaitForExit(20000)) { throw "the exe did not exit within 20 s of --exit" }
    if ($trayProc.ExitCode -ne 0) { throw "the exe exited with code $($trayProc.ExitCode), not 0" }
    Wait-Until "no process left from the test home" { -not (Own-Processes) } 20 | Out-Null
    $report.exit = "exit code 0, nothing left running"
    $script:trayProc = $null
  }

  Step "the installed Traybay's data and sign-in entry are as they were" {
    $after = Real-Fingerprint
    $same = ((ConvertTo-Json $realBefore -Depth 4) -eq (ConvertTo-Json $after -Depth 4))
    if (-not $same) {
      if ($strayBefore) {
        # Another Traybay runs here and writes its own files: only the
        # sign-in entry can be held against this run.
        if ((ConvertTo-Json $realBefore.signIn) -ne (ConvertTo-Json $after.signIn)) { throw "the sign-in entry changed" }
        $report.notes += "the installed Traybay's folder changed while another Traybay was running: not held against this run"
      } else {
        throw "the installed Traybay's folder or sign-in entry changed during the run"
      }
    }
  }
  Log "END"
} catch {
  $failed = $true
  Log "STOPPED: $($_.Exception.Message) at line $($_.InvocationInfo.ScriptLineNumber)"
  $report.error = "$($_.Exception.Message) (line $($_.InvocationInfo.ScriptLineNumber))"
  try { $h = Window-Handle; if ($h -ne [IntPtr]::Zero) { Dump-Tree (Win-El $h) "failure"; Shot $h "failure" } } catch { Log "note: no picture of the failure: $($_.Exception.Message)" }
} finally {
  if ($trayProc -and -not $trayProc.HasExited) {
    Start-Process $tray -ArgumentList "--exit" -Wait -ErrorAction SilentlyContinue
    try { Wait-Process -Id $trayProc.Id -Timeout 10 } catch { Stop-Process -Id $trayProc.Id -Force -ErrorAction SilentlyContinue }
  }
  Own-Processes | Stop-Process -Force -ErrorAction SilentlyContinue
  if ($watchdog) { Stop-Process -Id $watchdog.Id -Force -ErrorAction SilentlyContinue }
  if (Test-Path (Join-Path $home8 "logs")) { Copy-Item -Recurse -Force (Join-Path $home8 "logs") (Join-Path $out "logs") }
  $report | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $out "report.json")
}
# A run that stopped early fails the step, after the report is written, so
# the pictures can never go missing with CI still green.
if ($failed) { exit 1 }
