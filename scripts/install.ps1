<#
.SYNOPSIS
  Installs the portable Lightpad for the current user (no administrator rights).

.DESCRIPTION
  Copies lightpad.exe to %LOCALAPPDATA%\Programs\Lightpad and adds, for the current user: Start
  menu and desktop shortcuts, "Edit with Lightpad" in the Explorer context menu, the folder in
  the user PATH, "Open with" support and an entry in Settings > Apps (which runs
  uninstall.ps1). To leave some of it out:
    -NoDesktopShortcut  no desktop shortcut
    -NoExplorerMenu     no "Edit with Lightpad" in Explorer
    -NoPath             the user PATH is not changed
  (-ExplorerMenu and -AddToPath are still accepted; both are the default now.)

  Run from the unzipped folder:
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File install.ps1 [-NoDesktopShortcut] [-NoExplorerMenu] [-NoPath]
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Lightpad'),
    [switch]$NoDesktopShortcut,
    [switch]$NoExplorerMenu,
    [switch]$NoPath,
    # Older options, now the default (kept so existing commands still work).
    [switch]$ExplorerMenu,
    [switch]$AddToPath
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$src = Join-Path $here 'lightpad.exe'
if (-not (Test-Path $src)) { throw "lightpad.exe was not found next to install.ps1 ($here)" }
$InstallDir = $InstallDir.TrimEnd('\')

# A running copy keeps the exe locked.
$exe = Join-Path $InstallDir 'lightpad.exe'
$running = Get-Process -Name 'lightpad' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
if ($running) { throw 'Lightpad is running from the install folder: close it first (your session is kept).' }

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item $src $exe -Force
foreach ($f in @('LICENSE.txt', 'README.md', 'uninstall.ps1')) {
    $p = Join-Path $here $f
    if (Test-Path $p) { Copy-Item $p (Join-Path $InstallDir $f) -Force }
}

# Start menu and desktop shortcuts.
$shell = New-Object -ComObject WScript.Shell
$folders = @([Environment]::GetFolderPath('Programs'))
if (-not $NoDesktopShortcut) { $folders += [Environment]::GetFolderPath('DesktopDirectory') }
foreach ($folder in $folders) {
    $lnk = $shell.CreateShortcut((Join-Path $folder 'Lightpad.lnk'))
    $lnk.TargetPath = $exe
    $lnk.WorkingDirectory = $InstallDir
    $lnk.Description = 'Lightpad'
    $lnk.Save()
}

$hkcu = [Microsoft.Win32.Registry]::CurrentUser
$version = (Get-Item $exe).VersionInfo.ProductVersion

# Settings > Apps entry.
$k = $hkcu.CreateSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\LightpadPortable')
$ps = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$k.SetValue('DisplayName', 'Lightpad (portable)')
$k.SetValue('DisplayVersion', [string]$version)
$k.SetValue('Publisher', 'Simplest Soft')
$k.SetValue('DisplayIcon', "`"$exe`",0")
$k.SetValue('InstallLocation', $InstallDir)
$k.SetValue('UninstallString', "`"$ps`" -NoProfile -ExecutionPolicy RemoteSigned -File `"$(Join-Path $InstallDir 'uninstall.ps1')`"")
$k.SetValue('NoModify', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
$k.SetValue('NoRepair', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
$k.Close()

# "Open with" support.
$k = $hkcu.CreateSubKey('Software\Classes\Applications\lightpad.exe\shell\open\command')
$k.SetValue('', "`"$exe`" `"%1`"")
$k.Close()

if (-not $NoExplorerMenu) {
    # The .NET API takes the "*" key literally (the PowerShell registry provider would treat it
    # as a wildcard).
    $k = $hkcu.CreateSubKey('Software\Classes\*\shell\Lightpad')
    $k.SetValue('', 'Edit with Lightpad')
    $k.SetValue('Icon', "`"$exe`",0")
    $c = $k.CreateSubKey('command')
    $c.SetValue('', "`"$exe`" `"%1`"")
    $c.Close()
    $k.Close()
}

if (-not $NoPath) {
    $env_ = $hkcu.OpenSubKey('Environment', $true)
    $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
    $cur = ''
    if ($env_.GetValueNames() -contains 'Path') {
        $cur = [string]$env_.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $kind = $env_.GetValueKind('Path')
    }
    $parts = @($cur -split ';' | Where-Object { $_ })
    if ($parts -notcontains $InstallDir) {
        $new = (($parts + $InstallDir) -join ';')
        if ($cur.EndsWith(';')) { $new += ';' }  # keep the user's style
        $env_.SetValue('Path', $new, $kind)
    }
    $env_.Close()
    Write-Host 'Added to the user PATH (new terminals see it).'
}

Write-Host "Lightpad $version installed to $InstallDir"
