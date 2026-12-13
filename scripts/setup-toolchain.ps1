# Prepares the Rust GNU toolchain for building Lightpad without Visual Studio.
# No administrator rights needed.
#
#   powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\setup-toolchain.ps1
#
# windows-rs imports Win32 functions with raw-dylib. On the GNU target rustc creates the import
# libraries with a "dlltool" found on PATH. The MinGW dlltool shipped with rustup needs an
# assembler that is not shipped, so we use LLVM's: llvm-ar.exe acts as llvm-dlltool when it is
# started under a name containing "dlltool".
$ErrorActionPreference = 'Stop'

$toolchain = 'stable-x86_64-pc-windows-gnu'
& rustup toolchain install $toolchain --profile minimal --component clippy,rustfmt,llvm-tools
if ($LASTEXITCODE -ne 0) { throw 'rustup failed' }

$sysroot = (& rustc "+$toolchain" --print sysroot).Trim()
$llvmAr = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnu\bin\llvm-ar.exe'
if (-not (Test-Path $llvmAr)) { throw "llvm-ar.exe not found at $llvmAr" }

$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$target = Join-Path $cargoBin 'dlltool.exe'
$existing = Get-Command dlltool.exe -ErrorAction SilentlyContinue
if ($existing -and ($existing.Source -ne $target)) {
    Write-Host "A dlltool is already on PATH: $($existing.Source). Make sure it is llvm-dlltool or a full MinGW."
} else {
    Copy-Item -LiteralPath $llvmAr -Destination $target -Force
    Write-Host "Installed $target (a copy of llvm-ar acting as llvm-dlltool)."
}
Write-Host 'Toolchain ready. Build with: cargo build --release'
