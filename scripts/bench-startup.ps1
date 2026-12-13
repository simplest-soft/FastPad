<#
.SYNOPSIS
  Measures Lightpad startup: warm start with an empty session, and restoring 20 tabs.

.DESCRIPTION
  Runs the release exe with --bench-startup several times and reports the median of each
  metric. Uses its own temporary data folder (never %APPDATA%), deleted at the end.
  Results are written to benchmarks\startup.json.

  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\bench-startup.ps1
#>
[CmdletBinding()]
param(
    [string]$Exe = '',
    [int]$Runs = 10,
    [string]$Out = '',
    [switch]$NoBuild
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

# $PSScriptRoot is not reliable in parameter defaults on Windows PowerShell 5.1.
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path
if (-not $Exe) { $Exe = Join-Path $root 'target\release\lightpad.exe' }
if (-not $Out) { $Out = Join-Path $root 'benchmarks\startup.json' }
if (-not $NoBuild) {
    Push-Location $root
    try {
        & cargo build --release --quiet
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    } finally { Pop-Location }
}
$Exe = (Resolve-Path $Exe).Path

$work = Join-Path ([IO.Path]::GetTempPath()) ("lightpad-startup-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null

function Invoke-Startup([string]$DataDir, [string[]]$Files) {
    $json = Join-Path $work ("run-" + [Guid]::NewGuid().ToString('N') + '.json')
    $old = $env:LIGHTPAD_DATA_DIR
    $env:LIGHTPAD_DATA_DIR = $DataDir
    try {
        $argList = @('--bench-startup', ('"' + $json + '"')) + ($Files | ForEach-Object { '"' + $_ + '"' })
        $p = Start-Process -FilePath $Exe -ArgumentList $argList -PassThru -WindowStyle Normal
        if (-not $p.WaitForExit(30000)) {
            $p.Kill()
            throw 'Lightpad did not exit within 30 s'
        }
    } finally {
        $env:LIGHTPAD_DATA_DIR = $old
    }
    if (-not (Test-Path $json)) { throw 'no benchmark output was written' }
    $r = Get-Content -Raw -Path $json | ConvertFrom-Json
    Remove-Item $json
    return $r
}

function Get-Median([double[]]$Values) {
    $s = $Values | Sort-Object
    return [math]::Round($s[[int][math]::Floor($s.Count / 2)], 2)
}

function Measure-Case([string]$Name, [scriptblock]$Prepare) {
    $results = @()
    # One untimed run warms the file cache (the targets are for a warm start).
    $dir = & $Prepare
    [void](Invoke-Startup $dir @())
    for ($i = 0; $i -lt $Runs; $i++) {
        $dir = & $Prepare
        $results += Invoke-Startup $dir @()
    }
    $summary = [ordered]@{
        runs                 = $Runs
        tabs                 = ($results | Select-Object -Last 1).tabs
        process_init_ms      = Get-Median ($results | ForEach-Object { $_.process_init_ms })
        first_visible_ms     = Get-Median ($results | ForEach-Object { $_.first_visible_ms })
        first_interactive_ms = Get-Median ($results | ForEach-Object { $_.first_interactive_ms })
        session_restored_ms  = Get-Median ($results | ForEach-Object { $_.session_restored_ms })
        private_mb           = [math]::Round((Get-Median ($results | ForEach-Object { $_.private_bytes })) / 1MB, 2)
    }
    Write-Host ("{0,-14} visible {1,7} ms  interactive {2,7} ms  restored {3,7} ms  tabs {4,3}  private {5} MB" -f $Name, $summary.first_visible_ms, $summary.first_interactive_ms, $summary.session_restored_ms, $summary.tabs, $summary.private_mb)
    return $summary
}

try {
    # Case 1: empty session.
    $emptyDir = Join-Path $work 'empty'
    $empty = Measure-Case 'empty' {
        if (Test-Path $emptyDir) { Remove-Item -Recurse -Force $emptyDir }
        New-Item -ItemType Directory -Path $emptyDir | Out-Null
        $emptyDir
    }

    # Case 2: a session with 20 tabs (files and unsaved untitled text), restored each run.
    $files = Join-Path $work 'files'
    New-Item -ItemType Directory -Path $files | Out-Null
    $paths = @()
    for ($i = 1; $i -le 20; $i++) {
        $p = Join-Path $files ("file{0:D2}.rs" -f $i)
        $lines = 1..2000 | ForEach-Object { "fn f$_(x: u32) -> u32 { x * $_ } // line $_ of file $i" }
        [IO.File]::WriteAllLines($p, [string[]]$lines)
        $paths += $p
    }
    $sessionDir = Join-Path $work 'session20'
    New-Item -ItemType Directory -Path $sessionDir | Out-Null
    # Opening the files once creates the session; the bench run closes cleanly and saves it.
    [void](Invoke-Startup $sessionDir $paths)
    $restore = Measure-Case 'restore 20' { $sessionDir }

    $result = [ordered]@{
        machine     = [ordered]@{
            os  = [Environment]::OSVersion.VersionString
            cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
        }
        date        = (Get-Date).ToString('yyyy-MM-dd')
        exe_bytes   = (Get-Item $Exe).Length
        empty       = $empty
        restore_20  = $restore
        targets     = [ordered]@{ warm_visible_ms = 150; restore_20_ms = 60; private_mb = 8 }
    }
    $dirOut = Split-Path -Parent $Out
    if (-not (Test-Path $dirOut)) { New-Item -ItemType Directory -Path $dirOut | Out-Null }
    # BOM-less UTF-8 (Set-Content -Encoding UTF8 adds a BOM in Windows PowerShell 5.1).
    [IO.File]::WriteAllText($Out, ($result | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
    Write-Host "Written $Out"
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
