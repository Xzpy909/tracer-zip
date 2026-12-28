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
Check "it says whom to credit" ((Get-Content "$folder\Notice.txt" -Raw) -match "Copyright 2026 xzpy")
Check "our own license is there" ((Get-Content "$folder\Licenses.txt" -Raw) -match "Copyright \(c\) 2026 xzpy")
Check "the license of Membrane is there" ((Get-Content "$folder\Licenses.txt" -Raw) -match "Membrane contributors")

# .taf files, as the Explorer sees them
Add-Type -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives @"
using System;
using System.Runtime.InteropServices;
public static class Shell {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Info {
    public IntPtr Icon; public int Index; public uint Attributes;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Name;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)] public string Type;
  }
  [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
  static extern IntPtr SHGetFileInfo(string path, uint attributes, ref Info info, int size, uint flags);
  // The large icon and the type of a file with this name, which does not have to exist
  public static System.Drawing.Icon Look(string name, out string type) {
    var info = new Info();
    SHGetFileInfo(name, 0x80, ref info, Marshal.SizeOf(info), 0x100 | 0x400 | 0x10);
    type = info.Type;
    return info.Icon == IntPtr.Zero ? null : System.Drawing.Icon.FromHandle(info.Icon);
  }
}
"@
function Pixels($icon) {
  $image = $icon.ToBitmap()
  (0..($image.Width - 1) | ForEach-Object { $image.GetPixel($_, $_).ToArgb() }) -join " "
}
$type = ""
$icon = [Shell]::Look("Moonforge.taf", [ref]$type)
Check "Windows knows TAF archives" ($type -eq "TAF archive")
$ours = [System.Drawing.Icon]::new("$folder\taf-archive.ico", $icon.Width, $icon.Height)
Check "they have their icon" ((Pixels $icon) -eq (Pixels $ours))
$taf = "$PSScriptRoot\Moonforge & more.taf"
"not really an archive" > $taf
Start-Process $taf
Start-Sleep 5
$opened = @(Get-CimInstance Win32_Process -Filter "Name = 'tracer-zip.exe'")
Check "Tracer Zip opens them" ($opened.Count -eq 1 -and $opened[0].CommandLine.Contains("`"$taf`""))
Get-Process tracer-zip | Stop-Process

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

# An update starts from the version that people have, if there is one.
$new = (Get-FileHash $exe).Hash
$released = Get-Item "$PSScriptRoot\released\tracer-zip-*-setup.exe" -ErrorAction Ignore
if ($released) {
  Check "$($released.Name) installs" ((Run $released.FullName "/S") -eq 0)
  Check "it is another version" ((Get-FileHash $exe).Hash -ne $new)
}
$old = Start-Process $exe -PassThru
Start-Sleep 5
Remove-Item $menu

Check "it updates" ((Run $setup "/S /RELAUNCH") -eq 0)
Start-Sleep 5
$old.Refresh()
Check "the new version is there" ((Get-FileHash $exe).Hash -eq $new)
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
Check "not the program for .taf files" (-not (Test-Path "HKCU:\Software\Classes\.taf") -and -not (Test-Path "HKCU:\Software\Classes\TracerZip.taf"))
Check "not in the list of apps either" (-not (Test-Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tracer Zip"))
