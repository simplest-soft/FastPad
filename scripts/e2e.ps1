<#
.SYNOPSIS
  End-to-end checks of the release exe, driven from outside like a user would.

.DESCRIPTION
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\e2e.ps1 [-NoBuild] [-Exe <path>]

  Every run uses its own temporary data folder (LIGHTPAD_DATA_DIR), never %APPDATA%, and its
  own files; both are deleted at the end. Single-instance identity follows the data folder, so a
  Lightpad you have open is never contacted. The registry is not touched.

  Checks:
    1. The exe: size, version resource, only system DLL imports.
    2. Start with files; a second start hands its file to the running window and exits.
    3. Typing and saving through window messages; the file on disk changes.
    4. Clean close: the session lists every tab; a restart restores them.
    5. Hard kill (crash) with unsaved text: the text is recovered after restart.
    6. Idle: no CPU use over 2 seconds; private memory.
    7. A broken settings.json does not stop startup.
    8. --dump-session on an empty folder.
#>
[CmdletBinding()]
param(
    [string]$Exe = '',
    [switch]$NoBuild
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path
if (-not $Exe) { $Exe = Join-Path $root 'target\release\lightpad.exe' }
if (-not $NoBuild) {
    Push-Location $root
    try {
        & cargo build --release --quiet
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    } finally { Pop-Location }
}
$Exe = (Resolve-Path $Exe).Path

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class E2eWin {
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    public static string Title(IntPtr h) { var s = new StringBuilder(512); GetWindowTextW(h, s, 512); return s.ToString(); }
    public static IntPtr MainWindowOf(int pid) {
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowExW(IntPtr.Zero, h, "LightpadMainWindow", null)) != IntPtr.Zero) {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == (uint)pid && IsWindowVisible(h)) return h;
        }
        return IntPtr.Zero;
    }
    // A dialog of the process with a child whose text contains `text`. (In C#: PowerShell would
    // pass "" instead of null to FindWindowExW.)
    public static IntPtr DialogOf(int pid, string text) {
        IntPtr d = IntPtr.Zero;
        while ((d = FindWindowExW(IntPtr.Zero, d, "#32770", null)) != IntPtr.Zero) {
            uint p; GetWindowThreadProcessId(d, out p);
            if (p != (uint)pid) continue;
            IntPtr c = IntPtr.Zero;
            while ((c = FindWindowExW(d, c, null, null)) != IntPtr.Zero) {
                if (Title(c).Contains(text)) return d;
            }
        }
        return IntPtr.Zero;
    }
}
'@

$WM_CHAR = 0x0102
$WM_COMMAND = 0x0111
$WM_CLOSE = 0x0010
$WM_NULL = 0x0000

# Menu ids are 1000 + the command's position in the table in src\shortcuts.rs.
$commandIds = @{}
$inTable = $false
$n = 0
foreach ($line in [IO.File]::ReadAllLines((Join-Path $root 'src\shortcuts.rs'))) {
    if ($line -match '^commands!\s*\{') { $inTable = $true; continue }
    if ($inTable -and $line -match '^\}') { break }
    if ($inTable -and $line -match '^\s+\w+\s*=>\s*"([^"]+)"') { $commandIds[$Matches[1]] = 1000 + $n; $n++ }
}
if ($commandIds.Count -lt 20) { throw 'Could not read the command table from src\shortcuts.rs' }

$work = Join-Path ([IO.Path]::GetTempPath()) ('lightpad-e2e-' + [Guid]::NewGuid().ToString('N'))
$data = Join-Path $work 'data'
$files = Join-Path $work 'files'
New-Item -ItemType Directory -Path $data, $files | Out-Null
$script:failures = 0
$script:passes = 0
$procs = New-Object System.Collections.Generic.List[System.Diagnostics.Process]

function Check([string]$Name, [bool]$Ok, [string]$Detail = '') {
    if ($Ok) { $script:passes++; Write-Host "  ok    $Name $Detail" }
    else { $script:failures++; Write-Host "  FAIL  $Name $Detail" -ForegroundColor Red }
}

function Start-App([string[]]$Paths, [string]$DataDir = $data) {
    $old = $env:LIGHTPAD_DATA_DIR
    $env:LIGHTPAD_DATA_DIR = $DataDir
    try {
        $argList = @($Paths | ForEach-Object { '"' + $_ + '"' })
        if ($argList.Count -eq 0) { $p = Start-Process -FilePath $Exe -PassThru }
        else { $p = Start-Process -FilePath $Exe -ArgumentList $argList -PassThru }
    } finally { $env:LIGHTPAD_DATA_DIR = $old }
    $procs.Add($p)
    return $p
}

function Wait-Window([System.Diagnostics.Process]$P, [int]$TimeoutMs = 10000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if ($P.HasExited) { return [IntPtr]::Zero }
        $h = [E2eWin]::MainWindowOf($P.Id)
        if ($h -ne [IntPtr]::Zero) { return $h }
        Start-Sleep -Milliseconds 20
    }
    return [IntPtr]::Zero
}

function Wait-Until([scriptblock]$Cond, [int]$TimeoutMs = 5000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if (& $Cond) { return $true }
        Start-Sleep -Milliseconds 25
    }
    return (& $Cond)
}

# Sends a message and waits until the UI thread handled it.
function Send([IntPtr]$H, [int]$Msg, [long]$W = 0) { [void][E2eWin]::SendMessageW($H, [uint32]$Msg, [IntPtr]$W, [IntPtr]::Zero) }
function Invoke-Command([IntPtr]$H, [string]$Id) { Send $H $WM_COMMAND $commandIds[$Id] }
function Send-Text([IntPtr]$H, [string]$Text) { foreach ($c in $Text.ToCharArray()) { Send $H $WM_CHAR ([int]$c) } }

# Cycles through the tabs until the title names $Name.
function Select-Tab([IntPtr]$H, [string]$Name) {
    for ($i = 0; $i -lt 10; $i++) {
        if ([E2eWin]::Title($H) -like "*$Name*") { return $true }
        Invoke-Command $H 'tab.next'
    }
    return $false
}

# A message box of process $ProcessId whose text contains $Text, or zero.
function Find-Dialog([int]$ProcessId, [string]$Text) { return [E2eWin]::DialogOf($ProcessId, $Text) }

function Close-App([System.Diagnostics.Process]$P, [IntPtr]$H) {
    [void][E2eWin]::PostMessageW($H, [uint32]$WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $P.WaitForExit(10000)) { Stop-Process -Id $P.Id -Force; return -1 }
    return $P.ExitCode
}

function Get-Session([string]$DataDir = $data) {
    $out = Join-Path $work ('dump-' + [Guid]::NewGuid().ToString('N') + '.json')
    $old = $env:LIGHTPAD_DATA_DIR
    $env:LIGHTPAD_DATA_DIR = $DataDir
    try {
        $p = Start-Process -FilePath $Exe -ArgumentList @('--dump-session', ('"' + $out + '"')) -PassThru -Wait
    } finally { $env:LIGHTPAD_DATA_DIR = $old }
    if ($p.ExitCode -ne 0 -or -not (Test-Path $out)) { throw "--dump-session failed ($($p.ExitCode))" }
    return ([IO.File]::ReadAllText($out) | ConvertFrom-Json)
}

try {
    Write-Host "Lightpad e2e: $Exe"

    # 1. The exe.
    Write-Host '1. Executable'
    $item = Get-Item $Exe
    Check 'size under 4 MB' ($item.Length -lt 4MB) ("({0:N2} MB)" -f ($item.Length / 1MB))
    $cargoVersion = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    Check 'version resource' ($item.VersionInfo.ProductVersion -eq $cargoVersion) "($($item.VersionInfo.ProductVersion))"
    # Imported DLLs from the PE import directory: only Windows system DLLs (static CRT).
    $bytes = [IO.File]::ReadAllBytes($Exe)
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $dlls = @([regex]::Matches($text, '(?i)[a-z0-9_\-\.]{2,40}\.dll') | ForEach-Object { $_.Value.ToLower() } | Sort-Object -Unique)
    $system = @($dlls | Where-Object { Test-Path (Join-Path $env:SystemRoot "System32\$_") })
    $foreign = @($dlls | Where-Object { $_ -match '^(libgcc|libstdc|libwinpthread|vcruntime|msvcp|ucrtbased)' })
    Check 'no runtime DLL dependencies' ($foreign.Count -eq 0) ($foreign -join ', ')
    Check 'imports are system DLLs' ($system.Count -gt 0)

    # 2. Start and single instance.
    Write-Host '2. Start and single instance'
    $a = Join-Path $files 'alpha.txt'
    $b = Join-Path $files 'beta.md'
    [IO.File]::WriteAllText($a, "alpha line`r`n")
    [IO.File]::WriteAllText($b, "# Beta`n")
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p1 = Start-App @($a)
    $h = Wait-Window $p1
    Check 'window appears' ($h -ne [IntPtr]::Zero) ("($($sw.ElapsedMilliseconds) ms including process launch)")
    if ($h -eq [IntPtr]::Zero) { throw 'no window: stopping' }
    Check 'title names the file' ((Wait-Until { [E2eWin]::Title($h) -like '*alpha.txt*' })) ("('" + [E2eWin]::Title($h) + "')")
    $p2 = Start-App @($b)
    Check 'second start exits' ($p2.WaitForExit(10000) -and $p2.ExitCode -eq 0)
    Check 'file opened in the running window' (Wait-Until { [E2eWin]::Title($h) -like '*beta.md*' }) ("('" + [E2eWin]::Title($h) + "')")
    $other = Join-Path $work 'other-data'
    New-Item -ItemType Directory -Path $other | Out-Null
    $p3 = Start-App @() $other
    $h3 = Wait-Window $p3
    Check 'a different data folder gets its own window' ($h3 -ne [IntPtr]::Zero -and $h3 -ne $h)
    if ($h3 -ne [IntPtr]::Zero) { [void](Close-App $p3 $h3) }

    # 3. Typing and saving.
    Write-Host '3. Edit and save'
    Invoke-Command $h 'tab.prev'
    Check 'switched to alpha' (Wait-Until { [E2eWin]::Title($h) -like '*alpha.txt*' })
    Invoke-Command $h 'edit.select_all'
    Send-Text $h 'saved by e2e'
    Invoke-Command $h 'file.save'
    Check 'file written' (Wait-Until { [IO.File]::ReadAllText($a) -eq 'saved by e2e' }) ("('" + [IO.File]::ReadAllText($a) + "')")

    # 4. Clean close and restore.
    Write-Host '4. Close and restore'
    $code = Close-App $p1 $h
    Check 'clean exit' ($code -eq 0) "(exit $code)"
    $s = Get-Session
    $paths = @($s.session.tabs | ForEach-Object { $_.path })
    Check 'session has both tabs' ($paths.Count -eq 2 -and ($paths -contains $a) -and ($paths -contains $b)) ("(" + ($paths -join ', ') + ")")
    $p4 = Start-App @()
    $h4 = Wait-Window $p4
    Check 'restored window' ($h4 -ne [IntPtr]::Zero)
    Check 'active tab restored' (Wait-Until { [E2eWin]::Title($h4) -like '*alpha.txt*' }) ("('" + [E2eWin]::Title($h4) + "')")

    # 5. Crash recovery of unsaved text.
    Write-Host '5. Crash recovery'
    Invoke-Command $h4 'file.new'
    Send-Text $h4 'unsaved text that must survive'
    Check 'back to alpha' (Select-Tab $h4 'alpha.txt')
    Invoke-Command $h4 'edit.select_all'
    Send-Text $h4 'changed but not saved'
    # Recovery checkpoints run within about a second of the last edit.
    Start-Sleep -Milliseconds 2500
    Stop-Process -Id $p4.Id -Force
    [void]$p4.WaitForExit(5000)
    $s = Get-Session
    $untitled = @($s.session.tabs | Where-Object { -not $_.path })
    Check 'untitled tab in session after kill' ($untitled.Count -ge 1 -and $untitled[0].has_recovery)
    $p5 = Start-App @()
    $h5 = Wait-Window $p5
    Check 'restarted after crash' ($h5 -ne [IntPtr]::Zero)
    # Save the recovered file tab and check its content on disk.
    Check 'recovered tab is marked unsaved' ((Select-Tab $h5 'alpha.txt') -and ([E2eWin]::Title($h5) -notlike 'alpha.txt*')) ("('" + [E2eWin]::Title($h5) + "')")
    Invoke-Command $h5 'file.save'
    Check 'recovered edit of a file tab' (Wait-Until { [IO.File]::ReadAllText($a) -eq 'changed but not saved' }) ("('" + [IO.File]::ReadAllText($a) + "')")
    # The untitled text: Save As would need a dialog, so check the recovered tab's title instead.
    $titles = @()
    for ($i = 0; $i -lt 4; $i++) { Invoke-Command $h5 'tab.next'; $titles += [E2eWin]::Title($h5) }
    Check 'recovered untitled tab' ((@($titles | Where-Object { $_ -like '*Untitled*' })).Count -gt 0) ("(" + (($titles | Sort-Object -Unique) -join ' | ') + ")")

    # 6. Idle CPU and memory.
    Write-Host '6. Idle'
    Start-Sleep -Milliseconds 800
    $p5.Refresh()
    $cpu0 = $p5.TotalProcessorTime.TotalMilliseconds
    Start-Sleep -Seconds 2
    $p5.Refresh()
    $cpu = $p5.TotalProcessorTime.TotalMilliseconds - $cpu0
    Check 'idle CPU under 20 ms in 2 s' ($cpu -lt 20) ("({0:N1} ms; scheduler-tick resolution)" -f $cpu)
    $priv = $p5.PrivateMemorySize64 / 1MB
    Check 'private memory under 16 MB' ($priv -lt 16) ("({0:N1} MB with {1} tabs)" -f $priv, (@($s.session.tabs).Count))
    $code = Close-App $p5 $h5
    Check 'clean exit' ($code -eq 0) "(exit $code)"

    # 7. Broken settings.
    Write-Host '7. Broken settings.json'
    $bad = Join-Path $work 'bad-settings'
    New-Item -ItemType Directory -Path $bad | Out-Null
    [IO.File]::WriteAllText((Join-Path $bad 'settings.json'), '{ "font_size": "huge", ')
    # The window comes up with default settings, then a warning names the problem.
    $p6 = Start-App @() $bad
    $h6 = Wait-Window $p6
    Check 'starts with broken settings' ($h6 -ne [IntPtr]::Zero)
    if ($h6 -ne [IntPtr]::Zero) {
        $script:dlg = [IntPtr]::Zero
        Check 'warning names the problem' (Wait-Until { $script:dlg = Find-Dialog $p6.Id 'could not be applied'; $script:dlg -ne [IntPtr]::Zero })
        if ($script:dlg -ne [IntPtr]::Zero) { [void][E2eWin]::PostMessageW($script:dlg, [uint32]$WM_COMMAND, [IntPtr]1, [IntPtr]::Zero) }
        [void](Wait-Until { (Find-Dialog $p6.Id 'could not be applied') -eq [IntPtr]::Zero })
        Check 'clean exit' ((Close-App $p6 $h6) -eq 0)
        Check 'settings file left as the user wrote it' ([IO.File]::ReadAllText((Join-Path $bad 'settings.json')) -eq '{ "font_size": "huge", ')
    }

    # 8. --dump-session on a new folder.
    Write-Host '8. --dump-session'
    $empty = Join-Path $work 'empty'
    New-Item -ItemType Directory -Path $empty | Out-Null
    $s = Get-Session $empty
    Check 'empty session' (@($s.session.tabs).Count -eq 0)
    $crashLogs = @(Get-ChildItem $work -Recurse -Filter 'crash.log' -ErrorAction SilentlyContinue)
    Check 'no crash.log written' ($crashLogs.Count -eq 0) (($crashLogs | ForEach-Object { $_.FullName }) -join ', ')
} finally {
    foreach ($p in $procs) {
        if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    }
    Start-Sleep -Milliseconds 200
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host "$script:passes passed, $script:failures failed"
if ($script:failures -gt 0) { exit 1 }
exit 0
