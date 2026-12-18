<#
.SYNOPSIS
  Checks the code layout rules in docs\DEVELOPMENT.md: small files, tests outside src\.

.DESCRIPTION
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\check-structure.ps1 [-ReportOnly]

  - Every .rs file under src\, shell\src\ and tests\ has at most $MaxLines lines, except files
    in the data allowlist (they hold only tables, such as keyword lists).
  - No test module inside src\ or shell\src\ (#[cfg(test)] mod ...): tests live in tests\.
  Exit code 1 when a rule is broken, unless -ReportOnly.
#>
[CmdletBinding()]
param(
    [switch]$ReportOnly,
    [int]$MaxLines = 400
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path

# Files that contain only data (no logic); paths relative to the root, with backslashes.
$DataOnly = @()

$problems = New-Object System.Collections.Generic.List[string]
foreach ($dir in @('src', 'shell\src', 'tests')) {
    $full = Join-Path $root $dir
    if (-not (Test-Path $full)) { continue }
    foreach ($f in Get-ChildItem -Path $full -Recurse -Filter '*.rs' -File) {
        $rel = $f.FullName.Substring($root.Length + 1)
        $lines = [IO.File]::ReadAllLines($f.FullName)
        if ($lines.Count -gt $MaxLines -and $DataOnly -notcontains $rel) {
            $problems.Add(('{0}: {1} lines (max {2})' -f $rel, $lines.Count, $MaxLines))
        }
        if ($dir -ne 'tests') {
            for ($i = 0; $i -lt $lines.Count - 1; $i++) {
                if ($lines[$i].Trim() -eq '#[cfg(test)]' -and $lines[$i + 1] -match '^\s*(pub(\([^)]*\))?\s+)?mod\s') {
                    $problems.Add(('{0}:{1}: test module in the sources (move it to tests\)' -f $rel, ($i + 1)))
                }
            }
        }
    }
}

if ($problems.Count -eq 0) {
    Write-Host 'Structure checks passed.'
    exit 0
}
$problems | Sort-Object | ForEach-Object { Write-Host "  $_" }
Write-Host ('{0} structure problem(s).' -f $problems.Count)
if (-not $ReportOnly) { exit 1 }
