<#
.SYNOPSIS
  Prepares source-based coverage on the GNU toolchain (no administrator rights, no Visual Studio).

.DESCRIPTION
  The windows-gnu toolchains ship without the profiler runtime (profiler_builtins), so
  -C instrument-coverage cannot link. This script:
    1. installs nightly-x86_64-pc-windows-gnu with llvm-tools (llvm-profdata, llvm-cov);
    2. downloads llvm-mingw built with the SAME LLVM version as that nightly (the raw profile
       format must match), checks its SHA-256, and copies only libclang_rt.profile-x86_64.a
       to .tools\coverage\. scripts\coverage.ps1 links it with -Z no-profiler-runtime.

  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\setup-coverage.ps1

  When the nightly's LLVM version changes, update $Toolchain or the llvm-mingw pin together.
#>
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
$ProgressPreference = 'SilentlyContinue'

# Pins: the nightly and an llvm-mingw release built with the same LLVM (23.1.7).
$Toolchain = 'nightly-2026-12-04-x86_64-pc-windows-gnu'
$LlvmVersion = '23.1.7'
$LlvmMingwUrl = 'https://github.com/mstorsjo/llvm-mingw/releases/download/20261202/llvm-mingw-20261202-ucrt-x86_64.zip'
$LlvmMingwSha256 = '89853CEEAE5863C9E69B13576D0DA910B586AFF5B250A3A4C2951CD71B497158'
$RuntimeEntry = 'llvm-mingw-20261202-ucrt-x86_64/lib/clang/23/lib/windows/libclang_rt.profile-x86_64.a'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path
$tools = Join-Path $root '.tools'
$out = Join-Path $tools 'coverage'
if (-not (Test-Path $out)) { New-Item -ItemType Directory -Path $out | Out-Null }

& rustup toolchain install $Toolchain --profile minimal -c llvm-tools-preview
if ($LASTEXITCODE -ne 0) { throw 'rustup failed' }
$llvm = (& rustc "+$Toolchain" -vV | Select-String 'LLVM version: (.+)').Matches[0].Groups[1].Value.Trim()
if ($llvm -ne $LlvmVersion) { throw "The nightly uses LLVM $llvm but the profile runtime is for ${LlvmVersion}; update the pins." }

$lib = Join-Path $out 'libclang_rt.profile-x86_64.a'
if (-not (Test-Path $lib)) {
    $dl = Join-Path $tools 'downloads'
    if (-not (Test-Path $dl)) { New-Item -ItemType Directory -Path $dl | Out-Null }
    $zip = Join-Path $dl (Split-Path -Leaf $LlvmMingwUrl)
    if (-not (Test-Path $zip)) {
        Write-Host "Downloading $LlvmMingwUrl (about 190 MB, once)"
        Invoke-WebRequest -Uri $LlvmMingwUrl -OutFile $zip -UseBasicParsing
    }
    $hash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash
    if ($hash -ne $LlvmMingwSha256) { Remove-Item $zip; throw "SHA-256 mismatch for $zip (got $hash); removed." }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $z = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entry = $z.GetEntry($RuntimeEntry)
        if (-not $entry) { throw "$RuntimeEntry is not in the archive" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $lib, $true)
    } finally { $z.Dispose() }
}
[IO.File]::WriteAllText((Join-Path $out 'toolchain.txt'), $Toolchain)
Write-Host "Coverage ready: $Toolchain, runtime $lib"
