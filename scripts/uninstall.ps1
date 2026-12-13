<#
.SYNOPSIS
  Removes the portable Lightpad installed by install.ps1 (current user, no admin rights).

.DESCRIPTION
  Removes the program folder, Start menu shortcut, Settings > Apps entry, "Open with" and
  Explorer menu entries, and the PATH entry. Your settings, session and unsaved documents in
  %APPDATA%\Lightpad are kept unless -RemoveData is given.

  powershell -NoProfile -ExecutionPolicy RemoteSigned -File uninstall.ps1 [-RemoveData]
#>
[CmdletBinding()]
param(
    [string]$InstallDir = '',
    [switch]$RemoveData
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

# Default: the folder this script was installed to (next to lightpad.exe), else the standard one.
if (-not $InstallDir) {
    $here = Split-Path -Parent $MyInvocation.MyCommand.Path
    if (Test-Path (Join-Path $here 'lightpad.exe')) { $InstallDir = $here }
    else { $InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\Lightpad' }
}
$InstallDir = $InstallDir.TrimEnd('\')
$exe = Join-Path $InstallDir 'lightpad.exe'
$running = Get-Process -Name 'lightpad' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
if ($running) { throw 'Lightpad is running: close it first.' }

$hkcu = [Microsoft.Win32.Registry]::CurrentUser
$hkcu.DeleteSubKeyTree('Software\Microsoft\Windows\CurrentVersion\Uninstall\LightpadPortable', $false)
$hkcu.DeleteSubKeyTree('Software\Classes\Applications\lightpad.exe', $false)

# Only remove the Explorer entry if it points at this installation.
$k = $hkcu.OpenSubKey('Software\Classes\*\shell\Lightpad\command')
if ($k) {
    $cmd = [string]$k.GetValue('')
    $k.Close()
    if ($cmd -like "*$exe*") { $hkcu.DeleteSubKeyTree('Software\Classes\*\shell\Lightpad', $false) }
}

$env_ = $hkcu.OpenSubKey('Environment', $true)
if ($env_ -and ($env_.GetValueNames() -contains 'Path')) {
    $kind = $env_.GetValueKind('Path')
    $cur = [string]$env_.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $parts = @($cur -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ne $InstallDir) })
    $new = $parts -join ';'
    if ($new -and $cur.EndsWith(';')) { $new += ';' }  # keep the user's style
    if ($new -ne $cur) { $env_.SetValue('Path', $new, $kind) }
}
if ($env_) { $env_.Close() }

# Start menu and desktop shortcuts (the desktop one only if it still starts this copy).
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Lightpad.lnk'
if (Test-Path $lnk) { Remove-Item $lnk }
$lnk = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Lightpad.lnk'
if (Test-Path $lnk) {
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).TargetPath
    if ($target -and ($target.TrimEnd('\') -ieq (Join-Path $InstallDir 'lightpad.exe'))) { Remove-Item $lnk }
}

if (Test-Path $InstallDir) {
    # This script may be running from the folder: remove the files, then the folder if possible.
    foreach ($f in @('lightpad.exe', 'LICENSE.txt', 'README.md', 'uninstall.ps1')) {
        $p = Join-Path $InstallDir $f
        if (Test-Path $p) { Remove-Item $p -Force }
    }
    if (-not (Get-ChildItem $InstallDir)) { Remove-Item $InstallDir }
}

if ($RemoveData) {
    $data = Join-Path $env:APPDATA 'Lightpad'
    if (Test-Path $data) { Remove-Item -Recurse -Force $data }
    Write-Host 'Settings, session and recovery data removed.'
} else {
    Write-Host "Your settings and session are kept in $(Join-Path $env:APPDATA 'Lightpad')."
}
Write-Host 'Lightpad removed.'
