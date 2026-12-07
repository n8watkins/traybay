# msedgedriver for the Tauri app's window in the Bridge runs from 0.6.0
# (bridge.ps1 -R0Kind tauri): the driver must match the runner's WebView2
# runtime exactly. CI only: it names the driver in $GITHUB_ENV as NATIVE_DRIVER.
$ErrorActionPreference = "Stop"
$key = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$version = (Get-ItemProperty $key).pv
Write-Host "WebView2 $version"
foreach ($attempt in 1..3) {
  try { Invoke-WebRequest "https://msedgedriver.microsoft.com/$version/edgedriver_win64.zip" -OutFile edgedriver.zip; break }
  catch { if ($attempt -eq 3) { throw }; Write-Host "::warning::msedgedriver download failed (attempt $attempt of 3): $_"; Start-Sleep -Seconds (20 * $attempt) }
}
Expand-Archive edgedriver.zip -DestinationPath edgedriver -Force
"NATIVE_DRIVER=$PWD\edgedriver\msedgedriver.exe" | Out-File -Append $env:GITHUB_ENV
