<#
.SYNOPSIS
  Measures line coverage of the whole test suite and enforces the gates in docs\COVERAGE.md.

.DESCRIPTION
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\coverage.ps1 [-NoGate] [-Html]

  Needs scripts\setup-coverage.ps1 once. Builds instrumented tests into target\coverage (the
  normal target folder is untouched), runs every test (the testkit UI tests with one thread),
  merges the profiles and writes:
    target\coverage\summary.txt   per-file table
    target\coverage\summary.json  machine-readable (used by CI)
    target\coverage\html\         with -Html
  Exit code 1 when a gate fails (unless -NoGate).

  Gates (keep in sync with docs\COVERAGE.md):
    - every file of a core module: 100 % of lines
    - every other file (excluding src\testkit\): at least 95 % of lines
    - all of src\ together (excluding src\testkit\): at least 97 % of lines
#>
[CmdletBinding()]
param(
    [switch]$NoGate,
    [switch]$Html,
    [switch]$NoRun,
    # A regex of files to list uncovered lines for (e.g. 'convert'); implies no gate.
    [string]$Uncovered = '',
    # Write the full llvm-cov JSON export to this file (for tools; implies no gate).
    [string]$Export = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$CoreModules = @(
    'src\editor\', 'src\convert\', 'src\syntax\', 'src\storage\',
    'src\diff.rs', 'src\encoding\', 'src\recovery.rs', 'src\session.rs', 'src\search.rs',
    'src\config\', 'src\shortcuts\', 'src\format\', 'src\markdown\', 'src\document.rs',
    'src\tabs.rs', 'src\app\logic\'
)
$CoreGate = 100.0
$FileGate = 95.0
$OverallGate = 97.0

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path
$cov = Join-Path $root '.tools\coverage'
$runtime = Join-Path $cov 'libclang_rt.profile-x86_64.a'
if (-not (Test-Path $runtime)) { throw 'Run scripts\setup-coverage.ps1 first.' }
$toolchain = ([IO.File]::ReadAllText((Join-Path $cov 'toolchain.txt'))).Trim()
$target = Join-Path $root 'target\coverage'
$prof = Join-Path $target 'profraw'
$sysroot = (& rustc "+$toolchain" --print sysroot).Trim()
$llvmBin = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnu\bin'

# RUSTFLAGS replaces the rustflags of .cargo\config.toml, so repeat the linker settings.
$flags = @(
    '-C', 'linker-flavor=ld.lld', '-C', 'target-feature=+crt-static',
    # No cross-crate inlining: each test binary would get its own copy of small functions, and
    # llvm-cov counts the best single copy, not the union of what all copies ran.
    '-Z', 'cross-crate-inline-threshold=never',
    '-C', 'instrument-coverage', '-Z', 'no-profiler-runtime', '-C', "link-arg=$($runtime -replace '\\', '/')",
    '-C', 'link-dead-code', '-C', 'llvm-args=-instrprof-atomic-counter-update-all',
    '--cfg', 'coverage_nightly'
)
$env:RUSTFLAGS = $flags -join ' '
$env:CARGO_TARGET_DIR = $target
$env:LLVM_PROFILE_FILE = Join-Path $prof 'lt-%p-%m.profraw'
$testArgs = @("+$toolchain", 'test', '--release', '--workspace', '--features', 'lightpad/testkit,lightpad_shell/testkit')

Push-Location $root
try {
    if (-not $NoRun) {
        if (Test-Path $prof) { Remove-Item -Recurse -Force $prof }
        New-Item -ItemType Directory -Path $prof | Out-Null
        # One build of the library (with testkit) for every test: merging builds whose functions
        # differ by a cfg makes llvm-cov drop those functions' counts.
        & cargo @testArgs -- --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'tests failed under coverage' }
    }

    # Every instrumented test binary of both passes.
    $objects = New-Object System.Collections.Generic.List[string]
    foreach ($extra in @(, @('--workspace', '--features', 'lightpad/testkit,lightpad_shell/testkit'))) {
        # cargo's progress goes to stderr: in Windows PowerShell 5.1 a redirected native stderr
        # line is an error record, fatal under 'Stop'.
        $ErrorActionPreference = 'Continue'
        $json = & cargo "+$toolchain" test --release @extra --no-run --message-format=json 2>$null
        $ErrorActionPreference = 'Stop'
        foreach ($line in $json) {
            if ($line -notmatch '"executable":"') { continue }
            $o = $line | ConvertFrom-Json
            if ($o.reason -eq 'compiler-artifact' -and $o.executable -and $o.profile.test) { $objects.Add($o.executable) }
        }
    }
    $objects = @($objects | Sort-Object -Unique)
    if ($objects.Count -eq 0) { throw 'no test binaries found' }
    # Rebuilt binaries carry new symbol hashes: their functions would not match the recorded
    # profiles and would silently read as uncovered.
    $lastProfile = (Get-ChildItem $prof -Filter '*.profraw' | Sort-Object LastWriteTime | Select-Object -Last 1)
    if (-not $lastProfile) { throw 'no profiles recorded: run without -NoRun' }
    $stale = @($objects | Where-Object { (Get-Item $_).LastWriteTime -gt $lastProfile.LastWriteTime })
    if ($stale.Count -gt 0) { throw "the sources changed since the tests ran ($($stale.Count) rebuilt binaries): run without -NoRun" }

    $data = Join-Path $target 'merged.profdata'
    $raws = @(Get-ChildItem $prof -Filter '*.profraw' | ForEach-Object { $_.FullName })
    $list = Join-Path $target 'profraw-list.txt'
    [IO.File]::WriteAllLines($list, [string[]]$raws)
    & (Join-Path $llvmBin 'llvm-profdata.exe') merge -sparse "-f=$list" -o $data
    if ($LASTEXITCODE -ne 0) { throw 'llvm-profdata failed' }

    $objArgs = @($objects[0]) + @($objects | Select-Object -Skip 1 | ForEach-Object { @('-object', $_) })
    $ignore = '([\\/]\.cargo[\\/]|[\\/]rustc[\\/]|[\\/]\.rustup[\\/]|[\\/]tests[\\/]|[\\/]benches[\\/]|[\\/]examples[\\/]|[\\/]build[\\/]|build\.rs|[\\/]testkit[\\/]|[\\/]target[\\/])'
    if ($Export) {
        & (Join-Path $llvmBin 'llvm-cov.exe') export @objArgs "-instr-profile=$data" "-ignore-filename-regex=$ignore" | Set-Content -Encoding ascii $Export
        return
    }
    if ($Uncovered) {
        # Uncovered line ranges of the matching files, for writing tests.
        # lcov export uses the same line data as the report (show can print a merged count).
        $lcov = & (Join-Path $llvmBin 'llvm-cov.exe') export @objArgs "-instr-profile=$data" "-ignore-filename-regex=$ignore" -format=lcov
        $file = $null; $want = $false; $start = 0; $prev = 0; $out = New-Object Text.StringBuilder
        $flush = { if ($start) { [void]$out.AppendLine(('{0}:{1}{2}' -f $file, $start, $(if ($prev -ne $start) { "-$prev" } else { '' }))) } }
        foreach ($line in $lcov) {
            if ($line -match '^SF:(.+)$') { & $flush; $start = 0; $file = $Matches[1]; if ($file.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { $file = $file.Substring($root.Length + 1) }; $want = $file -match $Uncovered; continue }
            if (-not $want) { continue }
            if ($line -match '^DA:(\d+),0$') {
                $n = [int]$Matches[1]
                if ($start -and $n -eq $prev + 1) { $prev = $n } else { & $flush; $start = $n; $prev = $n }
            }
        }
        & $flush
        # Functions that never ran (closures too) count as missed lines in the report even when
        # other code on their line ran, so list them separately.
        $full = (& (Join-Path $llvmBin 'llvm-cov.exe') export @objArgs "-instr-profile=$data" "-ignore-filename-regex=$ignore") -join ''
        # Every test binary has its own record of each function: it never ran only if all are 0.
        $maxCount = @{}
        $where = @{}
        # Records are grouped by where the function starts: the library's unit-test binary has
        # copies of every function under other symbol names.
        foreach ($m in [regex]::Matches($full, '"count":(\d+),"filenames":\["([^"]+)"[^\]]*\],"mcdc_records":\[\],"name":"[^"]+","regions":\[\[(\d+),(\d+),')) {
            $name = $m.Groups[2].Value + ':' + $m.Groups[3].Value + ':' + $m.Groups[4].Value
            $c = [int64]$m.Groups[1].Value
            if (-not $maxCount.ContainsKey($name) -or $c -gt $maxCount[$name]) { $maxCount[$name] = $c }
            $where[$name] = @($m.Groups[2].Value, $m.Groups[3].Value)
        }
        $never = New-Object System.Collections.Generic.List[string]
        foreach ($name in $maxCount.Keys) {
            if ($maxCount[$name] -ne 0) { continue }
            $f = $where[$name][0] -replace '\\\\', '\'
            if (-not $f.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { continue }
            $f = $f.Substring($root.Length + 1) -replace '/', '\'
            if ($f -notmatch '^(src|shell\\src)\\' -or $f -match $ignore -or $f -notmatch $Uncovered) { continue }
            $never.Add("${f}:$($where[$name][1]) (function never ran)")
        }
        $never | Sort-Object -Unique | ForEach-Object { [void]$out.AppendLine($_) }
        Write-Host $out.ToString()
        return
    }
    $exportJson = & (Join-Path $llvmBin 'llvm-cov.exe') export @objArgs "-instr-profile=$data" -summary-only "-ignore-filename-regex=$ignore"
    if ($LASTEXITCODE -ne 0) { throw 'llvm-cov export failed' }
    $summaryData = ($exportJson -join "`n") | ConvertFrom-Json
    if ($Html) {
        & (Join-Path $llvmBin 'llvm-cov.exe') show @objArgs "-instr-profile=$data" "-ignore-filename-regex=$ignore" -format=html "-output-dir=$(Join-Path $target 'html')" -show-line-counts-or-regions
    }

    $rows = @()
    foreach ($f in $summaryData.data[0].files) {
        $rel = $f.filename
        if ($rel.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { $rel = $rel.Substring($root.Length + 1) }
        $l = $f.summary.lines
        $core = [bool]($CoreModules | Where-Object { $rel.StartsWith($_, [StringComparison]::OrdinalIgnoreCase) })
        $rows += [pscustomobject]@{ file = $rel; lines = $l.count; covered = $l.covered; percent = [math]::Round($l.percent, 2); core = $core }
    }
    $rows = $rows | Sort-Object file
    $total = ($rows | Measure-Object lines -Sum).Sum
    $covered = ($rows | Measure-Object covered -Sum).Sum
    $overall = if ($total) { [math]::Round(100.0 * $covered / $total, 2) } else { 0 }

    $sb = New-Object Text.StringBuilder
    [void]$sb.AppendLine(('{0,-34} {1,7} {2,7} {3,8}  {4}' -f 'file', 'lines', 'covered', 'percent', 'gate'))
    $failed = @()
    foreach ($r in $rows) {
        $gate = if ($r.core) { $CoreGate } else { $FileGate }
        $mark = if ($r.core) { "core $gate%" } else { "file $gate%" }
        if ($r.percent -lt $gate) { $mark += '  FAIL'; $failed += "$($r.file): $($r.percent)% < $gate%" }
        [void]$sb.AppendLine(('{0,-34} {1,7} {2,7} {3,7}%  {4}' -f $r.file, $r.lines, $r.covered, $r.percent, $mark))
    }
    [void]$sb.AppendLine(('{0,-34} {1,7} {2,7} {3,7}%  overall {4}%' -f 'TOTAL', $total, $covered, $overall, $OverallGate))
    if ($overall -lt $OverallGate) { $failed += "overall: $overall% < $OverallGate%" }
    $text = $sb.ToString()
    Write-Host $text
    [IO.File]::WriteAllText((Join-Path $target 'summary.txt'), $text)
    $summary = [ordered]@{ date = (Get-Date).ToString('yyyy-MM-dd'); toolchain = $toolchain; overall = $overall; gates = [ordered]@{ core = $CoreGate; file = $FileGate; overall = $OverallGate }; failures = $failed; files = $rows }
    [IO.File]::WriteAllText((Join-Path $target 'summary.json'), ($summary | ConvertTo-Json -Depth 4), (New-Object Text.UTF8Encoding($false)))

    if ($failed.Count -gt 0) {
        Write-Host 'Coverage gates failed:' -ForegroundColor Red
        $failed | ForEach-Object { Write-Host "  $_" -ForegroundColor Red }
        if (-not $NoGate) { exit 1 }
    } else {
        Write-Host 'Coverage gates passed.'
    }
} finally {
    Pop-Location
    Remove-Item Env:\RUSTFLAGS, Env:\CARGO_TARGET_DIR, Env:\LLVM_PROFILE_FILE -ErrorAction SilentlyContinue
}
