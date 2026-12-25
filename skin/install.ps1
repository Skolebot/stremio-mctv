# Puts the Safari look into Firefox. What was there before is kept next to it, with "before-safari" in its name.
$ErrorActionPreference = 'Stop'
$from = Split-Path -Parent $MyInvocation.MyCommand.Path
try { Start-Transcript "$from\install-log.txt" -Force | Out-Null } catch {}
$places = @("$env:APPDATA\Mozilla\Firefox\Profiles") + @(Get-ChildItem "$env:LOCALAPPDATA\Packages" -Directory -Filter 'Mozilla.Firefox*' -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName)\LocalCache\Roaming\Mozilla\Firefox\Profiles" })
$profiles = @($places | Where-Object { Test-Path $_ } | ForEach-Object { Get-ChildItem $_ -Directory } | Where-Object { Test-Path "$($_.FullName)\prefs.js" } | Sort-Object { (Get-Item "$($_.FullName)\prefs.js").LastWriteTime } -Descending)
if ($profiles.Count -eq 0) {
  Write-Host 'Firefox has no profile yet. Install it from firefox.com, open it once, close it, and run this again.'
  exit 1
}
$to = $profiles[0].FullName
while (Get-Process firefox -ErrorAction SilentlyContinue) {
  Write-Host 'Firefox is open. Close all its windows, then press Enter here.'
  [void](Read-Host)
}
Write-Host "Into $to"
$when = Get-Date -Format 'yyyyMMdd-HHmmss'
# (An earlier version of this look is just replaced.)
$ours = (Test-Path "$to\chrome\userChrome.css") -and (Select-String -Path "$to\chrome\userChrome.css" -Pattern 'Firefox as Safari in macOS' -SimpleMatch -Quiet)
if (-not $ours) { foreach ($name in 'chrome', 'user.js') {
  if (Test-Path "$to\$name") { Rename-Item "$to\$name" "$name.before-safari-$when" }
} }
New-Item -ItemType Directory -Force "$to\chrome" | Out-Null
Copy-Item "$from\chrome\*" "$to\chrome" -Recurse -Force
Copy-Item "$from\user.js" "$to\user.js" -Force
$log = ("$from\log.txt" | ConvertTo-Json)
[IO.File]::AppendAllText("$to\user.js", "`r`n// Where the glass writes what went wrong (never which pages).`r`nuser_pref(`"goldengate.log`", $log);`r`n")

# The buttons on the bar: new tab and all tabs are there, not beside the tabs.
Copy-Item "$to\prefs.js" "$to\prefs.js.before-safari-$when"
$utf8 = New-Object System.Text.UTF8Encoding $false
$text = [IO.File]::ReadAllText("$to\prefs.js", $utf8)
# The bookmarks' row is put away, as in Safari. (Ctrl+Shift+B in Firefox brings it back.)
$row = 'user_pref("browser.toolbars.bookmarks.visibility", "never");'
if (-not $ours) {
$text = [regex]::Replace($text, 'user_pref\("browser\.toolbars\.bookmarks\.visibility", "[a-z]*"\);\r?\n?', '')
$text = $text.TrimEnd() + "`r`n" + $row + "`r`n"
}
[IO.File]::WriteAllText("$to\prefs.js", $text, $utf8)
$bar = 'back-button', 'forward-button', 'stop-reload-button', 'customizableui-special-spring1', 'vertical-spacer', 'urlbar-container', 'customizableui-special-spring2', 'downloads-button'
$find = 'user_pref\("browser\.uiCustomization\.state", (".*")\);'
try {
  $m = [regex]::Match($text, $find)
  if ($m.Success) {
    $state = ConvertFrom-Json (ConvertFrom-Json $m.Groups[1].Value)
    foreach ($p in @($state.placements.PSObject.Properties)) {
      $p.Value = @($p.Value | Where-Object { $_ -ne 'new-tab-button' -and $_ -ne 'alltabs-button' })
    }
    $now = $state.placements.PSObject.Properties['nav-bar']
    if ($now) { $now.Value = @($now.Value) + 'new-tab-button' + 'alltabs-button' }
  } else {
    $state = @{ placements = @{ 'nav-bar' = @($bar) + 'new-tab-button' + 'alltabs-button'; 'TabsToolbar' = @('tabbrowser-tabs') }; seen = @(); dirtyAreaCache = @(); currentVersion = 28; newElementCount = 2 }
  }
  $line = 'user_pref("browser.uiCustomization.state", ' + (ConvertTo-Json ([string](ConvertTo-Json $state -Depth 10 -Compress))) + ');'
  if ($m.Success) { $text = $text.Remove($m.Index, $m.Length).Insert($m.Index, $line) } else { $text = $text.TrimEnd() + "`r`n" + $line + "`r`n" }
  [IO.File]::WriteAllText("$to\prefs.js", $text, $utf8)
} catch {
  Copy-Item "$to\prefs.js.before-safari-$when" "$to\prefs.js" -Force
  Write-Host "(The buttons stayed where they were: $($_.Exception.Message))"
}
# What draws the page's blur under the bar has to be started from Firefox's own folder: two small files there.
$exe = $null
foreach ($root in 'HKCU:', 'HKLM:') {
  $found = (Get-ItemProperty "$root\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\firefox.exe" -ErrorAction SilentlyContinue).'(default)'
  if ($found -and (Test-Path $found)) { $exe = $found; break }
}
if (-not $exe) { $exe = @("$env:ProgramFiles\Mozilla Firefox\firefox.exe", "$env:LOCALAPPDATA\Mozilla Firefox\firefox.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1 }
if (-not $exe) {
  Write-Host '(No ordinary Firefox folder found, so the page will not be blurred under the bar. That needs Firefox from firefox.com, not from the Microsoft Store.)'
} else {
  $dir = Split-Path -Parent $exe
  $pref = "$dir\defaults\pref"
  $same = { param($a, $b) (Test-Path $b) -and ((Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash) }
  # (An update that waits for Firefox's next start is a whole new folder, "updated": the files have to be in there too,
  # or they are gone after it.)
  $dirs = @(@($dir, "$dir\updated") | Where-Object { Test-Path "$_\firefox.exe" })
  $missing = @($dirs | Where-Object { -not ((& $same "$from\program\goldengate.cfg" "$_\goldengate.cfg") -and (& $same "$from\program\goldengate-prefs.js" "$_\defaults\pref\goldengate-prefs.js")) })
  $others = @(Get-ChildItem "$pref\*.js" -ErrorAction SilentlyContinue | Where-Object { $_.Name -ne 'goldengate-prefs.js' -and (Select-String -Path $_.FullName -Pattern 'general.config.filename' -SimpleMatch -Quiet) })
  if ($others.Count) {
    Write-Host "(Firefox already runs another start script, $($others[0].Name), so the page's blur was not put in.)"
  } elseif ($missing.Count) {
    Write-Host "Putting two small files into $dir"
    Write-Host 'Windows asks for permission, because it is a program folder.'
    $q = { param($t) "'" + $t.Replace("'", "''") + "'" }
    # (Short, because Windows cuts long commands off here.)
    $do = '$a = {0}; foreach ($d in {1}) {{ New-Item -ItemType Directory -Force "$d\defaults\pref" | Out-Null; Copy-Item -LiteralPath "$a\goldengate.cfg" $d -Force; Copy-Item -LiteralPath "$a\goldengate-prefs.js" "$d\defaults\pref" -Force }}' -f (& $q "$from\program"), (@($missing | ForEach-Object { & $q $_ }) -join ', ')
    try {
      Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($do)))
    } catch { Write-Host '(No permission given.)' }
    if (& $same "$from\program\goldengate.cfg" "$dir\goldengate.cfg") { Write-Host 'The page is blurred under the bar.' } else { Write-Host 'They were not put in: the look works, but without the page blurred under the bar.' }
  }
}
# (Firefox keeps a copy of what it read at the start: a new version has to be read again.)
$cache = $to.Replace($env:APPDATA, $env:LOCALAPPDATA) + '\startupCache'
if ((Test-Path $cache) -and $cache -like '*\Mozilla\Firefox\Profiles\*\startupCache') { Remove-Item "$cache\*" -Force -ErrorAction SilentlyContinue }

# The glass is Windows' own blur: without its "Transparency effects" the bar is plain grey.
try {
  Add-Type -Namespace GG -Name Win -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct Power { public byte Line; public byte Battery; public byte Percent; public byte Saver; public int Left; public int Full; }
[System.Runtime.InteropServices.DllImport("kernel32.dll")]
public static extern bool GetSystemPowerStatus(out Power power);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public static extern System.IntPtr SendMessageTimeout(System.IntPtr window, uint message, System.IntPtr w, string l, uint flags, uint wait, out System.IntPtr result);
'@
  $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
  $now = (Get-ItemProperty $key -ErrorAction SilentlyContinue).EnableTransparency
  if ($now -eq 0) {
    Write-Host ''
    Write-Host 'Transparency effects are OFF in Windows, so the bar would be plain grey instead of glass.'
    if ((Read-Host 'Turn them on? It changes Windows menus too. (y/n)') -match '^[yYjJ]') {
      Set-ItemProperty $key EnableTransparency 1 -Type DWord
      $result = [IntPtr]::Zero
      [void][GG.Win]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [IntPtr]::Zero, 'ImmersiveColorSet', 2, 2000, [ref]$result)
      Write-Host 'On. (To turn them off: Settings > Personalization > Colors > Transparency effects.)'
    }
  } else { Write-Host "Transparency effects are on in Windows ($now)." }
  $power = New-Object GG.Win+Power
  if ([GG.Win]::GetSystemPowerStatus([ref]$power) -and $power.Saver -eq 1) { Write-Host 'Energy saver is ON: Windows shows no glass until it is off (Settings > System > Power & battery).' }
  try {
    $saver = [Windows.System.Power.PowerManager, Windows.System.Power, ContentType = WindowsRuntime]::EnergySaverStatus
    Write-Host "Energy saver: $saver"
  } catch {}
} catch { Write-Host "(Could not check Windows' transparency: $($_.Exception.Message))" }
Write-Host ''
Write-Host 'Done. Open Firefox.'
