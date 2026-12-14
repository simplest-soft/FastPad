<#
.SYNOPSIS
  Builds the Lightpad release artifacts into dist\: portable zip, MSI and (optionally) MSIX.

.DESCRIPTION
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\package.ps1 [-Msix] [-Sign] [-Timestamp]

  - Portable zip: lightpad.exe, install.ps1 / uninstall.ps1, README, LICENSE.
  - MSI (WiX v3 through cargo-wix): per-user or per-machine, see wix\main.wxs.
  - MSIX (-Msix): includes the Windows 11 Explorer command (lightpad_shell.dll). It has the
    Microsoft Store identity (packaging\msix\AppxManifest.xml): upload it as is, the Store signs
    it. Installing it elsewhere needs a signature (-Sign with a certificate whose subject is the
    Store publisher) or Developer Mode with Add-AppxPackage -Register.
  - -Sign signs the exe, DLL and MSI with the certificate whose thumbprint is in
    .signing\thumbprint.txt (scripts\new-signing-cert.ps1) or given with -Thumbprint, and the
    MSIX too when the certificate's subject is the Store publisher.
    -Timestamp adds an RFC 3161 timestamp (network access to the timestamp server).

  Tools are downloaded on first use into .tools\ (git-ignored), from their official sources,
  with pinned versions and SHA-256 hashes. No administrator rights are needed.
#>
[CmdletBinding()]
param(
    [switch]$Msix,
    [switch]$NoMsi,
    [switch]$Sign,
    [string]$Thumbprint = '',
    [switch]$Timestamp,
    [string]$TimestampUrl = 'http://timestamp.digicert.com',
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
$ProgressPreference = 'SilentlyContinue'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path
$tools = Join-Path $root '.tools'
$dist = Join-Path $root 'dist'
$bin = Join-Path $root 'target\release'

# Pinned tool versions and hashes. Update both together.
$WixUrl = 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip'
$WixSha256 = '6AC824E1642D6F7277D0ED7EA09411A508F6116BA6FAE0AA5F2C7DAA2FF43D31'
$BuildToolsVersion = '10.0.28000.3231'
$BuildToolsSha256 = '8A4264AE5B6294FBE74718F954FE276A5EE88C0DF2B2483A6E5F53CE2BE963D0'
$CargoWixVersion = '0.3.9'

function Invoke-Native([string]$Exe, [string[]]$Arguments) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed with exit code $LASTEXITCODE" }
}

function Get-Download([string]$Url, [string]$File, [string]$Sha256) {
    $dl = Join-Path $tools 'downloads'
    if (-not (Test-Path $dl)) { New-Item -ItemType Directory -Path $dl | Out-Null }
    $path = Join-Path $dl $File
    if (-not (Test-Path $path)) {
        Write-Host "Downloading $Url"
        Invoke-WebRequest -Uri $Url -OutFile $path -UseBasicParsing
    }
    $hash = (Get-FileHash -Path $path -Algorithm SHA256).Hash
    if ($hash -ne $Sha256) {
        Remove-Item $path
        throw "SHA-256 mismatch for $File (got $hash). The download was removed."
    }
    return $path
}

function Expand-Zip([string]$Zip, [string]$Dest) {
    if (Test-Path $Dest) { Remove-Item -Recurse -Force $Dest }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($Zip, $Dest)
}

function Get-WixBin {
    $dir = Join-Path $tools 'wix314'
    if (-not (Test-Path (Join-Path $dir 'candle.exe'))) {
        Expand-Zip (Get-Download $WixUrl 'wix314-binaries.zip' $WixSha256) $dir
    }
    return $dir
}

function Get-CargoWix {
    $exe = Join-Path $tools 'cargo\bin\cargo-wix.exe'
    if (-not (Test-Path $exe)) {
        # cargo install builds outside this project and does not see .cargo\config.toml:
        # pass the same linker settings through the environment.
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'rust-lld'
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C linker-flavor=ld.lld -C target-feature=+crt-static'
        try {
            Invoke-Native 'cargo' @('install', 'cargo-wix', '--version', $CargoWixVersion, '--locked', '--root', (Join-Path $tools 'cargo'))
        } finally {
            Remove-Item Env:\CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER, Env:\CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS -ErrorAction SilentlyContinue
        }
    }
    return $exe
}

function Get-SdkTool([string]$Name) {
    $dir = Join-Path $tools "buildtools-$BuildToolsVersion"
    if (-not (Test-Path $dir)) {
        $pkg = Get-Download "https://api.nuget.org/v3-flatcontainer/microsoft.windows.sdk.buildtools/$BuildToolsVersion/microsoft.windows.sdk.buildtools.$BuildToolsVersion.nupkg" "buildtools-$BuildToolsVersion.nupkg" $BuildToolsSha256
        Expand-Zip $pkg $dir
    }
    $tool = Get-ChildItem -Path (Join-Path $dir 'bin') -Recurse -Filter $Name | Where-Object { $_.FullName -match '\\x64\\' } | Select-Object -First 1
    if (-not $tool) { throw "$Name was not found in the SDK build tools package" }
    return $tool.FullName
}

function Get-SigningThumbprint {
    if ($Thumbprint) { return $Thumbprint }
    $f = Join-Path $root '.signing\thumbprint.txt'
    if (-not (Test-Path $f)) { throw 'No certificate: run scripts\new-signing-cert.ps1 or pass -Thumbprint.' }
    return ([IO.File]::ReadAllText($f)).Trim()
}

function Invoke-Sign([string[]]$Files) {
    $tp = Get-SigningThumbprint
    $signtool = Get-SdkTool 'signtool.exe'
    $signArgs = @('sign', '/fd', 'SHA256', '/sha1', $tp, '/s', 'My')
    if ($Timestamp) { $signArgs += @('/tr', $TimestampUrl, '/td', 'SHA256') }
    Invoke-Native $signtool ($signArgs + $Files)
}

# ------------------------------------------------------------------ build

$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "Lightpad $version"
Push-Location $root
try {
    if (-not $SkipBuild) {
        Invoke-Native 'cargo' @('build', '--release', '--workspace')
    }
    foreach ($f in @('lightpad.exe', 'lightpad_shell.dll')) {
        if (-not (Test-Path (Join-Path $bin $f))) { throw "target\release\$f is missing (build first)" }
    }
    if (-not (Test-Path $dist)) { New-Item -ItemType Directory -Path $dist | Out-Null }

    if ($Sign) {
        Invoke-Sign @((Join-Path $bin 'lightpad.exe'), (Join-Path $bin 'lightpad_shell.dll'))
    }

    # Portable zip.
    $stage = Join-Path $dist 'portable'
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Path $stage | Out-Null
    Copy-Item (Join-Path $bin 'lightpad.exe') $stage
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $stage 'LICENSE.txt')
    Copy-Item (Join-Path $root 'README.md') $stage
    Copy-Item (Join-Path $root 'scripts\install.ps1') $stage
    Copy-Item (Join-Path $root 'scripts\uninstall.ps1') $stage
    $zip = Join-Path $dist "Lightpad-$version-x64-portable.zip"
    if (Test-Path $zip) { Remove-Item $zip }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
    Remove-Item -Recurse -Force $stage
    Write-Host "Portable: $zip"

    # MSI.
    if (-not $NoMsi) {
        $wixBin = Get-WixBin
        $cargoWix = Get-CargoWix
        $msi = Join-Path $dist "Lightpad-$version-x64.msi"
        Invoke-Native $cargoWix @('wix', '--package', 'lightpad', '--no-build', '--nocapture', '-b', $wixBin, '-o', $msi,
            # ICE57 is a known false positive for dual-purpose (per-user or per-machine) packages.
            '-L', '-sice:ICE57')
        if ($Sign) { Invoke-Sign @($msi) }
        Write-Host "MSI:      $msi"
    }

    # MSIX.
    if ($Msix) {
        $layout = Join-Path $dist 'msix-layout'
        if (Test-Path $layout) { Remove-Item -Recurse -Force $layout }
        New-Item -ItemType Directory -Path (Join-Path $layout 'Assets') | Out-Null
        Invoke-Native 'cargo' @('run', '--release', '--quiet', '--example', 'gen_msix_assets', '--', (Join-Path $layout 'Assets'))
        Copy-Item (Join-Path $bin 'lightpad.exe') $layout
        Copy-Item (Join-Path $bin 'lightpad_shell.dll') $layout
        Copy-Item (Join-Path $root 'LICENSE') (Join-Path $layout 'LICENSE.txt')
        $manifest = [IO.File]::ReadAllText((Join-Path $root 'packaging\msix\AppxManifest.xml'))
        $manifest = $manifest.Replace('__VERSION__', "$version.0")
        # A signature must come from a certificate whose subject is the manifest's publisher
        # exactly; with any other certificate the MSIX stays unsigned (the Store signs it).
        $publisher = ([xml]$manifest).Package.Identity.Publisher
        $signMsix = $false
        if ($Sign) {
            $subject = (Get-Item "Cert:\CurrentUser\My\$(Get-SigningThumbprint)").Subject
            $signMsix = $subject -eq $publisher
            if (-not $signMsix) { Write-Warning "MSIX left unsigned: the certificate is '$subject', the package publisher '$publisher'." }
        }
        [IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'), $manifest, (New-Object Text.UTF8Encoding($false)))
        $makeappx = Get-SdkTool 'makeappx.exe'
        $msixFile = Join-Path $dist "Lightpad-$version-x64.msix"
        Invoke-Native $makeappx @('pack', '/o', '/h', 'SHA256', '/d', $layout, '/p', $msixFile)
        Remove-Item -Recurse -Force $layout
        if ($signMsix) { Invoke-Sign @($msixFile) }
        Write-Host "MSIX:     $msixFile$(if (-not $signMsix) { ' (unsigned: for the Microsoft Store, which signs it, or Developer Mode)' })"
    }

    # Checksums: one list for the release notes, and one <package>.sha256 next to each package
    # for downloaders that fetch "file + .sha256". GNU format (lower-case hash, two spaces, name)
    # with LF line endings, so `sha256sum -c` accepts every file.
    Get-ChildItem $dist -File -Filter '*.sha256' | Remove-Item -Force
    $packages = Get-ChildItem $dist -File | Where-Object { $_.Extension -in '.zip', '.msi', '.msix' } | Sort-Object Name
    $sums = foreach ($p in $packages) {
        $line = '{0}  {1}' -f (Get-FileHash $p.FullName -Algorithm SHA256).Hash.ToLower(), $p.Name
        [IO.File]::WriteAllText("$($p.FullName).sha256", "$line`n")
        $line
    }
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), (($sums | ForEach-Object { "$_`n" }) -join ''))
    Write-Host 'Checksums: dist\SHA256SUMS.txt and dist\<package>.sha256'
} finally {
    Pop-Location
}
