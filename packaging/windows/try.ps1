# Installs Tracer Zip, tries its menu, updates it while it is open, and uninstalls it. The workflow
# "Package" runs it next to the installer and show.exe, as a user who is not an administrator:
# Windows leaves the menus of a single user out of programs that run as an administrator.

$ErrorActionPreference = "Stop"
# These are still the ones of the user who started this, and Windows finds other folders with them.
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$profiles = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList"
$env:USERPROFILE = (Get-ItemProperty "$profiles\$sid").ProfileImagePath
$env:APPDATA = "$env:USERPROFILE\AppData\Roaming"
$env:LOCALAPPDATA = "$env:USERPROFILE\AppData\Local"
$env:TEMP = $env:TMP = "$env:LOCALAPPDATA\Temp"
$null = mkdir $env:TEMP -Force
$folder = "$env:LOCALAPPDATA\Programs\Tracer Zip"
$exe = "$folder\tracer-zip.exe"
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Tracer Zip.lnk"
$setup = (Get-Item "$PSScriptRoot\tracer-zip-*-setup.exe").FullName
function Check($what, $isTrue) { if ($isTrue) { "ok: $what" } else { throw "Wrong: $what" } }
function Run($path, $arguments) {
  $p = Start-Process $path -ArgumentList $arguments -PassThru
  $null = $p.Handle
  if (-not $p.WaitForExit(60000)) { throw "$path does not end" }
  $p.ExitCode
}

Check "it installs" ((Run $setup "/S") -eq 0)
Check "the program is there" (Test-Path $exe)
Check "the shortcut is there" (Test-Path $menu)

# The menu, as the Explorer gets it
$files = "$PSScriptRoot\Moonforge & more"
$null = mkdir $files
"a forge on the moon" > "$files\notes.txt"
function Menu($file, $entry) {
  # Into a file, because a pipe stays open for as long as the program that the entry starts.
  $list = "$PSScriptRoot\$(New-Guid).txt"
  $p = Start-Process "$PSScriptRoot\show.exe" "`"$file`" `"$entry`"" -PassThru -RedirectStandardOutput $list
  $null = $p.Handle
  if (-not $p.WaitForExit(60000)) { throw "The menu does not end for $file" }
  $lines = Get-Content $list -Encoding utf8
  if ($p.ExitCode) {
    $lines | Out-Host
    throw "The menu does not work for $file"
  }
  $lines
}
$lines = Menu $files "Add to ZIP"
$lines
Check "the menu has the name" (($lines -join "`n") -match "Add to ZIP \| Moonforge && more\.zip")
$zip = "$PSScriptRoot\Moonforge & more.zip"
Check "the menu makes an archive" (Test-Path $zip)
Remove-Item $files -Recurse
Menu $zip "Extract to folder"
Check "the menu extracts it" (Test-Path "$files\notes.txt")
Get-Process tracer-zip -ErrorAction Ignore | Stop-Process

$old = Start-Process $exe -PassThru
Start-Sleep 5
Remove-Item $menu

Check "it updates" ((Run $setup "/S /RELAUNCH") -eq 0)
Start-Sleep 5
$old.Refresh()
Check "the old one still runs" (-not $old.HasExited)
Check "it has another name now" (Test-Path "$folder\replaced-*.exe")
Check "the new one was started" (@(Get-Process tracer-zip).Count -eq 2)
Check "the shortcut stays deleted" (-not (Test-Path $menu))

Get-Process tracer-zip | Stop-Process
Start-Sleep 2
# The uninstaller goes on as a copy of itself.
$null = Run "$folder\uninstall.exe" "/S"
for ($i = 0; $i -lt 20 -and (Test-Path $folder); $i++) { Start-Sleep 1 }
Check "nothing is left" (-not (Test-Path $folder))
Check "not in the menu" (-not (Test-Path -LiteralPath "HKCU:\Software\Classes\*\shellex\ContextMenuHandlers\Tracer Zip"))
Check "not in the list of apps either" (-not (Test-Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tracer Zip"))
