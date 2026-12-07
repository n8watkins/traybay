# The native shell's updater end to end on a Windows runner (CI's "Native
# update (Windows)" job): a test build of the shell (the test-updates feature,
# which trusts a throwaway key fixed at compile time) is installed with the
# native installer under a test name, then:
#
#   1. a bad signature: Install downloads the update and refuses it; the copy
#      keeps running and nothing is installed;
#   2. an update: Install downloads and verifies it, stops the host, starts
#      the setup with /P /UPDATE /R /ARGS and exits; the setup installs the
#      new version and starts it with the same arguments, which takes the
#      host lock at once (so the old copy had released it);
#   3. safe mode: with update checks off and TRAYBAY_TEST_FAIL_STARTS=2, two
#      starts fail (exit code 101), the third installs the newer version
#      before it starts, and the new version the setup starts finds nothing
#      newer, runs normally and resets the start counter after 30 s;
#   4. an install over a running copy: the setup closes the copy hosting a
#      fake app through the Restart Manager (WM_QUERYENDSESSION and
#      WM_ENDSESSION with ENDSESSION_CLOSEAPP), and the copy stops at once,
#      as Exit does: the host stops (its lock released, the lease's heartbeat
#      ends), the fake app keeps running, the start is not counted as
#      failed, and the log ends with "exited (0)";
#   5. another program holding the exe open (as Explorer or a scanner can) is
#      left running by the setup, which closes only Traybay's own copy and
#      still installs;
#   6. an update that cannot close the app (a test setup's switch keeps the
#      copy running) fails with exit code 2, keeps the installed version, its
#      exe and the running copy, and logs why.
#
# The setups' own log ("%TEMP%\<product> setup.log") is printed at the end,
# and a watcher prints the process count and free memory every 30 s.
#
# Each setup carries a build of its own version, so the restarted copies
# report the version they were updated to.
#
# Runs on a CI runner only (CI=true): it installs and uninstalls a test
# product and starts and stops its exe. Never on a PC someone is using.
#
#   powershell -File native\tests\update\native-update.ps1 -Old <V setup> `
#     -Update <V+1 setup> -UpdateSig <its .sig> -BadSig <a .sig by another key> `
#     -UpdateVersion <V+1> -Rescue <V+2 setup> -RescueSig <its .sig> `
#     -RescueVersion <V+2> -Fake <traybay-fake-module.exe> `
#     -Product "Traybay Update CI" -Out update-native
param(
  [Parameter(Mandatory)] [string]$Old,
  [Parameter(Mandatory)] [string]$OldVersion,
  [Parameter(Mandatory)] [string]$Update,
  [Parameter(Mandatory)] [string]$UpdateSig,
  [Parameter(Mandatory)] [string]$UpdateVersion,
  [Parameter(Mandatory)] [string]$BadSig,
  [Parameter(Mandatory)] [string]$Rescue,
  [Parameter(Mandatory)] [string]$RescueSig,
  [Parameter(Mandatory)] [string]$RescueVersion,
  [Parameter(Mandatory)] [string]$Fake,
  [Parameter(Mandatory)] [string]$Product,
  [string]$Out = "update-native",
  [string]$Work = (Join-Path $env:RUNNER_TEMP "native-update"),
  [int]$Port = 8765
)
$ErrorActionPreference = "Stop"
if ($env:CI -ne "true") { throw "This test installs and runs a test product: CI runners only (CI=true)." }
if ($Product -notmatch "CI") { throw "-Product must be a test name (with CI in it), never Traybay's own" }

New-Item -ItemType Directory -Force $Work, $Out | Out-Null
$out = (Resolve-Path $Out).Path
$feedDir = Join-Path $Work "feed"
New-Item -ItemType Directory -Force $feedDir | Out-Null
$installDir = Join-Path $env:LOCALAPPDATA "Programs\$Product"
$exe = Join-Path $installDir "traybay.exe"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$Product"
$feedUrl = "http://127.0.0.1:$Port/latest.json"
$fakePath = Join-Path $Work "fake-app\fakeapp.exe"
$results = [ordered]@{}
$server = $null
$setupProc = $null

function Note($text) { Write-Host $text; Add-Content (Join-Path $out "native-update.log") $text }
function Mark($text) { Write-Host ("[{0:HH:mm:ss.fff}] {1}" -f (Get-Date), $text) }
function Fail($text) { throw "FAILED: $text" }

function Wait-Until([scriptblock]$Condition, [int]$Seconds, [string]$What) {
  $end = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $end) {
    if (& $Condition) { return }
    Start-Sleep -Milliseconds 250
  }
  Fail "$What (waited $Seconds s)"
}

function Installed-Version {
  (Get-ItemProperty -Path $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion
}

# Starts a setup (never with -Wait, which waits for every process it starts
# too), saying when in the console.
function Start-Setup($path, [string[]]$Arguments) {
  Write-Host ("[{0:HH:mm:ss.fff}] Starting {1} {2}" -f (Get-Date), (Split-Path -Leaf $path), ($Arguments -join " "))
  Start-Process -FilePath $path -ArgumentList $Arguments -PassThru
}

# The setups' own log of what held the exe and what they closed.
$setupLog = Join-Path $env:TEMP "$Product setup.log"
function Setup-Log { if (Test-Path -LiteralPath $setupLog) { Get-Content -Raw -LiteralPath $setupLog } else { "" } }

# The traybay.exe processes running from the test install folder.
function Running-Copies {
  @(Get-CimInstance Win32_Process -Filter "Name = 'traybay.exe'" -OperationTimeoutSec 20 |
    Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($installDir + "\", [StringComparison]::OrdinalIgnoreCase) })
}

function Fake-Processes {
  @(Get-CimInstance Win32_Process -Filter "Name = 'fakeapp.exe'" -OperationTimeoutSec 20 | Where-Object { $_.ExecutablePath -ieq $fakePath })
}

# The lease as the host wrote it (pid, heartbeat as text, hosted ids).
function Lease($home8) {
  $t = $null
  try { $t = [IO.File]::ReadAllText((Join-Path $home8 "run\host.json")) } catch { return $null }
  $p = [regex]::Match($t, '"pid"\s*:\s*(\d+)').Groups[1].Value
  $hb = [regex]::Match($t, '"heartbeat"\s*:\s*"([^"]+)"').Groups[1].Value
  $hosting = [regex]::Match($t, '"hosting"\s*:\s*\[([^\]]*)\]').Groups[1].Value
  if (-not $p -or -not $hb) { return $null }
  [pscustomobject]@{
    hostPid   = [int]$p
    heartbeat = $hb
    hosting   = @([regex]::Matches($hosting, '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
  }
}

function Write-Utf8($path, $text) { [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding $false)) }

function Log-Text($home8) {
  $log = Get-ChildItem (Join-Path $home8 "logs") -Filter "traybay*.log" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if ($log) { Get-Content -Raw $log.FullName } else { "" }
}

function Copy-Logs($home8, $name) {
  $dest = Join-Path $out "logs-$name"
  New-Item -ItemType Directory -Force $dest | Out-Null
  Copy-Item (Join-Path $home8 "logs\*") $dest -ErrorAction SilentlyContinue
}

# The feed, as App release writes it (scripts/updater-feed.mjs), naming the
# setup on this server.
function Publish($version, $setup, $sig) {
  $name = Split-Path -Leaf $setup
  Copy-Item $setup (Join-Path $feedDir $name) -Force
  node scripts/updater-feed.mjs --version $version --out (Join-Path $feedDir "latest.json") `
    --platform windows-x86_64 --url "http://127.0.0.1:$Port/$name" --sig $sig --allow-http
  if ($LASTEXITCODE -ne 0) { Fail "updater-feed.mjs" }
}

# Starts the installed exe in its own home, with the test feed; returns the
# process.
function Start-Copy($home8, [string[]]$Arguments, [hashtable]$Extra = @{}) {
  New-Item -ItemType Directory -Force $home8 | Out-Null
  $env:TRAYBAY_HOME = $home8
  $env:TRAYBAY_UPDATE_FEED = $feedUrl
  foreach ($k in $Extra.Keys) { Set-Item "env:$k" $Extra[$k] }
  try {
    if ($Arguments.Count -gt 0) { Start-Process -FilePath $exe -ArgumentList $Arguments -PassThru }
    else { Start-Process -FilePath $exe -PassThru }
  } finally {
    foreach ($k in $Extra.Keys) { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
  }
}

# Asks the copy of $home8 to exit, then waits until no copy runs.
function Stop-Copies($home8) {
  $env:TRAYBAY_HOME = $home8
  $p = Start-Process -FilePath $exe -ArgumentList "--exit" -PassThru
  $p.WaitForExit(30000) | Out-Null
  Wait-Until { (Running-Copies).Count -eq 0 } 30 "every test copy exited"
}

# The runner has been lost during this test with no log left: a watcher in
# the same console says, every 30 s, how many processes run and how much
# memory is free, so the last lines before a loss show the trend.
$watchScript = 'while ($true) { $os = Get-CimInstance Win32_OperatingSystem -OperationTimeoutSec 10 -ErrorAction SilentlyContinue; [Console]::WriteLine(("[watch {0:HH:mm:ss}] {1} processes, {2:N0} MB free" -f (Get-Date), (Get-Process).Count, ($os.FreePhysicalMemory / 1024))); Start-Sleep -Seconds 30 }'
$watcher = Start-Process -FilePath (Get-Process -Id $PID).Path -NoNewWindow -PassThru -ArgumentList "-NoProfile", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($watchScript)))
$holder = $null

try {
  # ---- the feed server and the installed old version ------------------------
  $server = Start-Process -FilePath python -ArgumentList "-m", "http.server", "$Port", "--bind", "127.0.0.1", "--directory", $feedDir -PassThru -WindowStyle Hidden
  Wait-Until { try { (Invoke-WebRequest "http://127.0.0.1:$Port/" -UseBasicParsing -TimeoutSec 2).StatusCode -eq 200 } catch { $false } } 30 "the feed server answers"

  $p = Start-Setup $Old @("/S")
  if (-not $p.WaitForExit(180000)) { Fail "the old installer did not finish in 180 s" }
  if ($p.ExitCode -ne 0) { Fail "the old installer exited with $($p.ExitCode)" }
  if (-not (Test-Path $exe)) { Fail "the old installer put no exe at $exe" }
  if ((Installed-Version) -ne $OldVersion) { Fail "installed version is '$(Installed-Version)', not $OldVersion" }
  Note "Installed $Product $OldVersion at $exe"

  # ---- 1. a bad signature is refused ----------------------------------------
  Publish $UpdateVersion $Update $BadSig
  $homeA = Join-Path $Work "home-bad"
  $a = Start-Copy $homeA @("--install-update")
  Wait-Until { (Log-Text $homeA) -match "The update was not installed: (the signature does not match|the signature or key cannot be read)" } 120 "the bad signature is refused"
  Start-Sleep -Seconds 2
  if ($a.HasExited) { Fail "the copy exited after refusing the update (exit $($a.ExitCode))" }
  if ((Installed-Version) -ne $OldVersion) { Fail "a refused update changed the installed version to $(Installed-Version)" }
  if ((Log-Text $homeA) -match "Starting the setup") { Fail "a setup was started after a bad signature" }
  Stop-Copies $homeA
  Copy-Logs $homeA "bad-signature"
  $results.badSignature = "refused; still running; nothing installed"
  Note "1. Bad signature: refused, nothing installed"

  # ---- 2. an update, as a click installs it ---------------------------------
  Publish $UpdateVersion $Update $UpdateSig
  $homeB = Join-Path $Work "home-update"
  Mark "2. the copy installs the update: it starts the setup itself"
  $b = Start-Copy $homeB @("--install-update", "--autostart")
  $oldPid = $b.Id
  Wait-Until { $b.HasExited } 180 "the old copy exits for the setup"
  if ($b.ExitCode -ne 0) { Fail "the old copy exited with $($b.ExitCode)" }
  Wait-Until { (Installed-Version) -eq $UpdateVersion } 120 "the setup installs $UpdateVersion"
  Wait-Until { @(Running-Copies | Where-Object { $_.ProcessId -ne $oldPid }).Count -eq 1 } 60 "the setup starts the new copy"
  $new = Running-Copies | Select-Object -First 1
  Note "Restarted: $($new.CommandLine)"
  if ($new.CommandLine -notmatch "--autostart") { Fail "the restarted copy lost its arguments: $($new.CommandLine)" }
  if ($new.CommandLine -match "--install-update") { Fail "the restarted copy got the test switch: $($new.CommandLine)" }
  Wait-Until { (Log-Text $homeB) -match "Traybay $([regex]::Escape($UpdateVersion)) started \(native shell" } 60 "the restarted copy, at $UpdateVersion, starts its host"
  $log = Log-Text $homeB
  $stop = $log.IndexOf("Stopping the host for the update")
  $setup = $log.IndexOf("Starting the setup")
  $exited = $log.IndexOf("exits for the update's setup")
  $restarted = $log.LastIndexOf("started (native shell")
  if ($stop -lt 0 -or $setup -lt 0 -or $exited -lt 0) { Fail "the log lacks the hand-off lines" }
  if (-not ($stop -lt $setup -and $setup -lt $exited -and $exited -lt $restarted)) { Fail "the hand-off ran out of order (stop $stop, setup $setup, exit $exited, restart $restarted)" }
  if ($log -notmatch "verified: timestamp:\d+ file:[^\r\n]* version:$([regex]::Escape($UpdateVersion))") { Fail "the log does not show the signed version" }
  if ($log -notmatch "Starting the setup: `"[^`"]+`" /P /UPDATE /R /ARGS --autostart\r?\n") { Fail "the setup was not started with /P /UPDATE /R /ARGS --autostart" }
  if ($log -match "cannot start|another .* is running") { Fail "the restarted copy found the host lock taken" }
  Stop-Copies $homeB
  Copy-Logs $homeB "update"
  $results.update = "installed $UpdateVersion; host stopped before the setup; restarted with --autostart and took the host lock"
  Note "2. Update: $OldVersion to $UpdateVersion, restarted with its arguments"

  # ---- 3. safe mode ---------------------------------------------------------
  Publish $RescueVersion $Rescue $RescueSig
  $homeC = Join-Path $Work "home-safe"
  New-Item -ItemType Directory -Force $homeC | Out-Null
  # Update checks off: safe mode installs anyway.
  Set-Content -Path (Join-Path $homeC "settings.json") -Value '{ "schemaVersion": 1, "updates": { "check": false } }' -Encoding UTF8
  $fail = @{ TRAYBAY_TEST_FAIL_STARTS = "2" }
  foreach ($n in 1, 2) {
    $c = Start-Copy $homeC @() $fail
    if (-not $c.WaitForExit(60000)) { Fail "failing start $n did not end" }
    if ($c.ExitCode -ne 101) { Fail "failing start $n exited with $($c.ExitCode), not 101" }
    $count = (Get-Content (Join-Path $homeC "start-count")).Trim()
    if ($count -ne "$n") { Fail "after failing start $n the counter is $count" }
  }
  if ((Installed-Version) -ne $UpdateVersion) { Fail "a failing start changed the installed version" }
  Mark "3. the third start runs safe mode: it starts the setup itself"
  $c = Start-Copy $homeC @() $fail
  $thirdPid = $c.Id
  Wait-Until { $c.HasExited } 180 "the third start installs and exits"
  if ($c.ExitCode -ne 0) { Fail "the third start exited with $($c.ExitCode)" }
  Wait-Until { (Installed-Version) -eq $RescueVersion } 120 "safe mode installs $RescueVersion"
  $log = Log-Text $homeC
  if ($log -notmatch "Safe mode: 2 starts in a row failed") { Fail "the third start did not run safe mode" }
  if ($log -notmatch "Safe mode: installing the update") { Fail "safe mode did not install" }
  if ((Get-Content (Join-Path $homeC "safe-mode-tried")).Trim() -ne $RescueVersion) { Fail "safe mode did not record $RescueVersion" }
  # The copy the setup starts is the new version: safe mode finds nothing
  # newer, it starts normally, and is healthy after 30 s.
  Wait-Until { @(Running-Copies | Where-Object { $_.ProcessId -ne $thirdPid }).Count -eq 1 } 60 "the setup starts the new copy"
  Wait-Until { (Log-Text $homeC) -match "Traybay $([regex]::Escape($RescueVersion)) started \(native shell" } 60 "the new copy runs $RescueVersion"
  if ((Log-Text $homeC) -notmatch "Safe mode: no newer version; starting normally") { Fail "the new copy's safe mode did not find itself up to date" }
  Wait-Until { (Log-Text $homeC) -match "Started cleanly; the start counter is reset" } 90 "the new copy runs 30 s"
  $count = (Get-Content (Join-Path $homeC "start-count")).Trim()
  if ($count -ne "0") { Fail "the counter is $count after a healthy start" }
  Stop-Copies $homeC
  Copy-Logs $homeC "safe-mode"
  $results.safeMode = "two starts failed with 101; the third installed $RescueVersion with checks off; the new copy ran $RescueVersion, found nothing newer and reset the counter"
  Note "3. Safe mode: installed $RescueVersion after two failed starts"

  # ---- 4. an install over a running copy ------------------------------------
  # Installing by hand while Traybay runs: the setup's Restart Manager asks
  # the copy to close (ENDSESSION_CLOSEAPP), and it must stop as Exit does,
  # at once; it once logged the end and kept its host running until the
  # Restart Manager gave up about 30 s later.
  $homeD = Join-Path $Work "home-close"
  $runD = Join-Path $homeD "run"
  $fakeDir = Split-Path -Parent $fakePath
  New-Item -ItemType Directory -Force (Join-Path $homeD "modules"), $runD, $fakeDir | Out-Null
  Copy-Item -LiteralPath $Fake $fakePath -Force
  $manifest = [ordered]@{
    contract = 3; id = "fake"; name = "Close test app"; version = "1.0.0"; group = "Test"; installDir = $fakeDir
    status = [ordered]@{ type = "file"; intervalSeconds = 1 }
    run = [ordered]@{ program = "fakeapp.exe"; args = @("--id", "fake", "--status", "file", "--interval-seconds", "1", "--run-dir", $runD, "--exit-after-seconds", "900"); stop = [ordered]@{ type = "terminate"; graceSeconds = 5 } }
    autoStartDefault = $true
  }
  Write-Utf8 (Join-Path $homeD "modules\fake.json") ($manifest | ConvertTo-Json -Depth 6)
  $d = Start-Copy $homeD @()
  $fakes = $null
  Wait-Until { $script:fakes = @(Fake-Processes); $script:fakes.Count -eq 1 } 60 "the copy starts the fake app"
  $fakePid = $fakes[0].ProcessId
  Wait-Until { $l = Lease $homeD; $l -and $l.hostPid -eq $d.Id -and ($l.hosting -contains "fake") } 30 "the copy's lease hosts the fake app"
  if ((Get-Content (Join-Path $homeD "start-count")).Trim() -ne "1") { Fail "the start was not counted" }

  # The setup of the version installed now, silent and without /R: it closes
  # the copy, installs and starts nothing.
  $setupStarted = Get-Date
  $setupProc = Start-Setup $Rescue @("/S")
  Wait-Until { $d.HasExited } 15 "the copy exits when the setup closes it"
  $closedIn = [math]::Round(((Get-Date) - $setupStarted).TotalSeconds, 1)
  if (-not $setupProc.WaitForExit(120000)) { Fail "the setup did not finish" }
  if ($setupProc.ExitCode -ne 0) { Fail "the setup exited with $($setupProc.ExitCode)" }
  if ($d.ExitCode -ne 0) { Fail "the closed copy exited with $($d.ExitCode)" }
  if ((Installed-Version) -ne $RescueVersion) { Fail "the setup changed the installed version to $(Installed-Version)" }
  if (@(Running-Copies).Count -ne 0) { Fail "the silent setup started a copy" }

  $log = Log-Text $homeD
  $asked = $log.IndexOf("An installer asks to close the app (Restart Manager); Traybay stops as on Exit")
  $hostStopped = $log.LastIndexOf("Traybay host stopped; apps keep running")
  $exitedLine = $log.LastIndexOf("Traybay exited (0)")
  if ($asked -lt 0) { Fail "the log does not show the close request" }
  if (-not ($asked -lt $hostStopped -and $hostStopped -lt $exitedLine)) { Fail "the copy did not stop its host and exit cleanly (request $asked, host stopped $hostStopped, exited $exitedLine)" }
  if ($log -match "did not stop within") { Fail "the copy exited only after the time limit" }
  if ((Setup-Log) -notmatch "Closing $([regex]::Escape($Product)): '[^']*' \(pid $($d.Id),") { Fail "the setup's log does not show it closing pid $($d.Id)" }
  # (The host lock and the lease are released by the "host stopped" line
  # above: once the process has exited, checking the lock itself proves
  # nothing.)
  # An end on purpose: the start is not counted as failed.
  $count = (Get-Content (Join-Path $homeD "start-count")).Trim()
  if ($count -ne "0") { Fail "the start counter is $count after the close" }
  # The hosted app keeps running, as on Exit.
  $fakesAfter = @(Fake-Processes)
  if ($fakesAfter.Count -ne 1 -or $fakesAfter[0].ProcessId -ne $fakePid) { Fail "the fake app (pid $fakePid) did not keep running: $(@($fakesAfter | ForEach-Object { $_.ProcessId }) -join ', ')" }
  Copy-Logs $homeD "close-for-install"
  $results.closeForInstall = "the setup closed the copy in $closedIn s; host stopped, exited (0), counter 0; fake app pid $fakePid kept running"
  Note "4. Install over a running copy: closed in $closedIn s, cleanly; the fake app kept running"

  # ---- 5. another program holding the exe is left alone ---------------------
  # Explorer reading the exe's icon or a virus scanner holds it open too. The
  # setup closes only Traybay's own copies: it once shut down every holder
  # of the file through the Restart Manager, which can end Explorer. Here a
  # PowerShell opens the exe (sharing it, as such readers do) next to a
  # running copy.
  $homeE = Join-Path $Work "home-holder"
  $heldMarker = Join-Path $Work "holder.ready"
  $quote = { param($s) "'" + ($s -replace "'", "''") + "'" }
  $holdScript = "`$f = [IO.File]::Open($(& $quote $exe), 'Open', 'Read', 'ReadWrite, Delete'); Set-Content -LiteralPath $(& $quote $heldMarker) 'held'; Start-Sleep -Seconds 600; `$f.Close()"
  $e = Start-Copy $homeE @()
  Wait-Until { (Log-Text $homeE) -match "started \(native shell" } 60 "the copy starts"
  $holder = Start-Process -FilePath (Get-Process -Id $PID).Path -WindowStyle Hidden -PassThru -ArgumentList "-NoProfile", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($holdScript)))
  Wait-Until { Test-Path -LiteralPath $heldMarker } 60 "the other program holds the exe"
  $p = Start-Setup $Rescue @("/S")
  if (-not $p.WaitForExit(120000)) { Fail "the setup did not finish with another program holding the exe" }
  $setupText = Setup-Log
  if ($holder.HasExited) { Fail "the setup ended the other program that held the exe (pid $($holder.Id), exit $($holder.ExitCode))" }
  if ($p.ExitCode -ne 0) { Fail "the setup exited with $($p.ExitCode) with another program holding the exe" }
  if (-not $e.HasExited -or $e.ExitCode -ne 0) { Fail "the copy was not closed cleanly next to the other program" }
  if ($setupText -notmatch "Left running: '[^']*' \(pid $($holder.Id),") { Fail "the setup's log does not list the other program (pid $($holder.Id)) as left running" }
  if ((Log-Text $homeE) -notmatch "Traybay exited \(0\)") { Fail "the copy did not exit cleanly next to the other program" }
  if ((Installed-Version) -ne $RescueVersion) { Fail "the setup changed the installed version to $(Installed-Version)" }
  Stop-Process -Id $holder.Id -Force -ErrorAction SilentlyContinue
  Copy-Logs $homeE "holder"
  $results.otherHolder = "the setup closed the copy (pid $($e.Id)), left the other holder (pid $($holder.Id)) running and exited 0"
  Note "5. Another program holding the exe: left running; the copy closed; the setup succeeded"

  # ---- 6. an update that cannot close the app fails cleanly -----------------
  # The exe is replaced by renaming, which works while it runs: an update
  # that went on after failing to close the app once "succeeded" and left the
  # old version running. A test setup's switch leaves the copy running (as an
  # app that cannot be closed would); the update must fail with exit code 2,
  # leave the installed version and exe alone, and say why in its log.
  $homeF = Join-Path $Work "home-unclosable"
  $f = Start-Copy $homeF @()
  Wait-Until { (Log-Text $homeF) -match "started \(native shell" } 60 "the copy starts"
  $exeHash = (Get-FileHash -LiteralPath $exe).Hash
  $oldAsideBefore = Test-Path -LiteralPath "$exe.old"
  $env:TRAYBAY_TEST_SETUP_KEEPS_APP = "1"
  try { $p = Start-Setup $Update @("/S", "/UPDATE", "/R", "/ARGS", "--autostart") }
  finally { Remove-Item env:TRAYBAY_TEST_SETUP_KEEPS_APP -ErrorAction SilentlyContinue }
  if (-not $p.WaitForExit(120000)) { Fail "the update that cannot close the app did not finish" }
  if ($p.ExitCode -ne 2) { Fail "the update that cannot close the app exited with $($p.ExitCode), not 2" }
  if ((Installed-Version) -ne $RescueVersion) { Fail "the failed update changed the installed version to $(Installed-Version)" }
  if ((Get-FileHash -LiteralPath $exe).Hash -ne $exeHash) { Fail "the failed update replaced the exe" }
  if (-not $oldAsideBefore -and (Test-Path -LiteralPath "$exe.old")) { Fail "the failed update renamed the running exe aside" }
  if ($f.HasExited) { Fail "the copy the update could not close exited (exit $($f.ExitCode))" }
  # /R starts the app again; that launch hands over to the copy that runs.
  Wait-Until { @(Running-Copies).Count -eq 1 } 30 "only the copy that ran is left"
  if (@(Running-Copies)[0].ProcessId -ne $f.Id) { Fail "the copy that runs is not the one that ran before the update" }
  $setupText = Setup-Log
  if ($setupText -notmatch "Test: 1 copy\(ies\) of $([regex]::Escape($Product)) are not asked to close") { Fail "the setup's log does not show the test switch" }
  if ($setupText -notmatch "Not installed: 1 copy\(ies\) of $([regex]::Escape($Product)) still run from [^\r\n]* after 5 tries") { Fail "the setup's log does not say why the update failed" }
  Stop-Copies $homeF
  Copy-Logs $homeF "unclosable"
  $results.unclosable = "the update exited 2, kept $RescueVersion and its exe, left the copy (pid $($f.Id)) running, and logged why"
  Note "6. An update that cannot close the app: failed with exit code 2; $RescueVersion and its copy kept"

  $results.passed = $true
} catch {
  $results.passed = $false
  $results.error = "$_"
  Note "$_"
  foreach ($h in "home-bad", "home-update", "home-safe", "home-close", "home-holder", "home-unclosable") { if (Test-Path (Join-Path $Work $h)) { Copy-Logs (Join-Path $Work $h) "$h-at-failure" } }
} finally {
  foreach ($p in Running-Copies) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
  foreach ($p in Fake-Processes) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
  if ($holder) { Stop-Process -Id $holder.Id -Force -ErrorAction SilentlyContinue }
  if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
  # A setup still running (step 4 failing early) holds the uninstaller open.
  if ($setupProc -and -not $setupProc.WaitForExit(120000)) { Stop-Process -Id $setupProc.Id -Force -ErrorAction SilentlyContinue }
  foreach ($p in Running-Copies) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
  $uninstaller = Join-Path $installDir "uninstall.exe"
  try {
    if (Test-Path $uninstaller) {
      $u = Start-Setup $uninstaller @("/S")
      if (-not $u.WaitForExit(120000)) { Note "The uninstaller did not finish in 120 s" }
    }
  } catch { Note "The test product could not be uninstalled: $($_.Exception.Message)" }
  Write-Host "---- the setups' log ($setupLog) ----"
  Write-Host (Setup-Log)
  if (Test-Path -LiteralPath $setupLog) { Copy-Item -LiteralPath $setupLog (Join-Path $out "setup.log") -ErrorAction SilentlyContinue }
  $results | ConvertTo-Json | Set-Content (Join-Path $out "report.json")
  if ($watcher) { Stop-Process -Id $watcher.Id -Force -ErrorAction SilentlyContinue }
}
if (-not $results.passed) { exit 1 }
Note "All native update checks passed"
