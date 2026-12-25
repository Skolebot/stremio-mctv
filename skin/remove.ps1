# Back to the ordinary Firefox. What the look changed is put aside, not deleted, and the settings it made are taken back.
$ErrorActionPreference = 'Stop'
while (Get-Process firefox -ErrorAction SilentlyContinue) {
  Write-Host 'Firefox is open. Close all its windows, then press Enter here.'
  [void](Read-Host)
}
$when = Get-Date -Format 'yyyyMMdd-HHmmss'
$utf8 = New-Object System.Text.UTF8Encoding $false
$places = @("$env:APPDATA\Mozilla\Firefox\Profiles") + @(Get-ChildItem "$env:LOCALAPPDATA\Packages" -Directory -Filter 'Mozilla.Firefox*' -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName)\LocalCache\Roaming\Mozilla\Firefox\Profiles" })
$done = $false
foreach ($profile in @($places | Where-Object { Test-Path $_ } | ForEach-Object { Get-ChildItem $_ -Directory })) {
  $at = $profile.FullName
  if (-not (Test-Path "$at\chrome\userChrome.css") -or -not (Select-String -Path "$at\chrome\userChrome.css" -Pattern 'Firefox as Safari in macOS' -SimpleMatch -Quiet)) { continue }
  if ((Test-Path "$at\user.js") -and (Test-Path "$at\prefs.js")) {
    # (Firefox keeps what user.js once set, so those lines go too.)
    $names = @([regex]::Matches([IO.File]::ReadAllText("$at\user.js", $utf8), '(?m)^user_pref\("([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
    $keep = @([IO.File]::ReadAllLines("$at\prefs.js", $utf8) | Where-Object { $m = [regex]::Match($_, '^user_pref\("([^"]+)"'); -not ($m.Success -and $names -contains $m.Groups[1].Value) })
    Copy-Item "$at\prefs.js" "$at\prefs.js.with-safari-$when"
    [IO.File]::WriteAllLines("$at\prefs.js", $keep, $utf8)
  }
  Rename-Item "$at\chrome" "chrome.safari-off-$when"
  if (Test-Path "$at\user.js") { Rename-Item "$at\user.js" "user.js.safari-off-$when" }
  $cache = $at.Replace($env:APPDATA, $env:LOCALAPPDATA) + '\startupCache'
  if ((Test-Path $cache) -and $cache -like '*\Mozilla\Firefox\Profiles\*\startupCache') { Remove-Item "$cache\*" -Force -ErrorAction SilentlyContinue }
  Write-Host "Turned off in $at"
  $done = $true
}
foreach ($dir in "$env:ProgramFiles\Mozilla Firefox", "$env:LOCALAPPDATA\Mozilla Firefox") {
  if (-not (Test-Path "$dir\goldengate.cfg") -and -not (Test-Path "$dir\updated\goldengate.cfg")) { continue }
  Write-Host "Windows asks for permission to take two small files out of $dir"
  # ("updated" is an update that waits for Firefox's next start.)
  $do = "Remove-Item -LiteralPath '$dir\goldengate.cfg', '$dir\defaults\pref\goldengate-prefs.js', '$dir\updated\goldengate.cfg', '$dir\updated\defaults\pref\goldengate-prefs.js' -Force -ErrorAction SilentlyContinue"
  try { Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($do))) } catch { Write-Host '(No permission given: they stay, but do nothing without the rest.)' }
  $done = $true
}
Write-Host ''
if ($done) { Write-Host 'Done. Open Firefox. (Where the buttons are on the bar stays as it is: right-click the bar > Customize Toolbar.)' } else { Write-Host 'The look was not in Firefox.' }
