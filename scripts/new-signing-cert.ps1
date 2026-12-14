<#
.SYNOPSIS
  Creates a self-signed code-signing certificate for test builds (no admin rights needed).

.DESCRIPTION
  The certificate goes to Cert:\CurrentUser\My. Its public part is exported to
  .signing\Lightpad-test.cer and its thumbprint to .signing\thumbprint.txt, which
  scripts\package.ps1 -Sign uses. .signing\ is in .gitignore: never commit it.

  With -ExportPfx the private key is also exported (for CI secrets). The password comes from
  the LIGHTPAD_PFX_PASSWORD environment variable; it is never written to disk or the console.

  Machines that should install a test-signed MSIX must trust the certificate: an administrator
  imports the .cer once into Cert:\LocalMachine\TrustedPeople. Releases should be signed with a
  certificate from a public CA (or Microsoft Trusted Signing) instead.

  powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\new-signing-cert.ps1
#>
[CmdletBinding()]
param(
    # The Microsoft Store publisher (packaging\msix\AppxManifest.xml), so test-signed MSIX
    # packages have the same identity as the Store's.
    [string]$Subject = 'CN=35F3AD5E-D69B-43E0-8A32-68B836A001CF',
    [int]$Years = 3,
    [switch]$ExportPfx
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..')).Path
$dir = Join-Path $root '.signing'
if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }

$cert = New-SelfSignedCertificate -Type Custom -Subject $Subject -KeyUsage DigitalSignature `
    -FriendlyName 'Lightpad test signing' -CertStoreLocation 'Cert:\CurrentUser\My' `
    -NotAfter (Get-Date).AddYears($Years) `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')

$cer = Join-Path $dir 'Lightpad-test.cer'
Export-Certificate -Cert $cert -FilePath $cer | Out-Null
[IO.File]::WriteAllText((Join-Path $dir 'thumbprint.txt'), $cert.Thumbprint)

if ($ExportPfx) {
    if (-not $env:LIGHTPAD_PFX_PASSWORD) { throw 'Set LIGHTPAD_PFX_PASSWORD to export the private key.' }
    $pw = ConvertTo-SecureString -String $env:LIGHTPAD_PFX_PASSWORD -AsPlainText -Force
    Export-PfxCertificate -Cert $cert -FilePath (Join-Path $dir 'Lightpad-test.pfx') -Password $pw | Out-Null
    Write-Host 'Private key exported to .signing\Lightpad-test.pfx (keep it secret).'
}

Write-Host "Certificate: $($cert.Subject)"
Write-Host "Thumbprint:  $($cert.Thumbprint)"
Write-Host "Public part: $cer"
Write-Host 'To install test-signed MSIX packages on a machine, an administrator runs once:'
Write-Host "  Import-Certificate -FilePath `"$cer`" -CertStoreLocation Cert:\LocalMachine\TrustedPeople"
