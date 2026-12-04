<#
.SYNOPSIS
Creates ClueHost's driver signing certificate, once, and hands it to CI.

.DESCRIPTION
The build signs the virtual gamepad driver (the pinned VHF package, which its producer ships
unsigned) with this certificate, and ClueHostSetup.exe trusts it on install. This script:

  1. creates a self-signed code-signing certificate (RSA 3072, SHA-256, 20 years), in memory only:
     nothing is added to any certificate store on this PC;
  2. saves the private key as a password-protected PFX outside the repository (default
     %USERPROFILE%\ClueHost-signing\), plus the public .cer next to it;
  3. stores the PFX and its password as the repository secrets CLUEHOST_GAMEPAD_PFX_BASE64 and
     CLUEHOST_GAMEPAD_PFX_PASSWORD (gh secret set --repo DanielD2G/ClueHost), unless -SkipSecrets;
  4. writes the certificate's thumbprint into src_assets/windows/drivers/vhf-gamepad/install.ps1
     ($pinnedGamepadSignerThumbprint): public, and the only signer that script trusts. Commit it.

Keep the PFX and its password somewhere safe (a password manager and a backup). Losing them means a
new certificate: a new thumbprint to commit, and PCs trusting the new one on their next update.
Never commit the PFX.

Needs: Windows PowerShell 5.1 or PowerShell 7, and gh signed in with access to the repository's
secrets (gh auth status).

.EXAMPLE
.\tools\clue\new-signing-cert.ps1
#>
[CmdletBinding()]
param(
    [string]$OutDir = (Join-Path $env:USERPROFILE 'ClueHost-signing'),
    [string]$Repository = 'DanielD2G/ClueHost',
    [string]$Subject = 'CN=ClueHost Driver Signing',
    [int]$Years = 20,
    # Don't touch the repository secrets (set them by hand later).
    [switch]$SkipSecrets,
    # Replace a thumbprint already pinned in install.ps1 (a new certificate).
    [switch]$Rotate,
    # The PFX password, instead of asking for it (tests).
    [securestring]$PfxPassword
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$pinFile = Join-Path $repo 'src_assets\windows\drivers\vhf-gamepad\install.ps1'
$pinPattern = "(?m)^\`$pinnedGamepadSignerThumbprint = '([0-9A-Fa-f]{40})?'(?=\r?$)"

$script = [IO.File]::ReadAllText($pinFile)
$current = [regex]::Match($script, $pinPattern)
if (-not $current.Success) { throw "No `$pinnedGamepadSignerThumbprint line in $pinFile." }
if ($current.Groups[1].Value -and -not $Rotate) {
    throw "A certificate is already pinned ($($current.Groups[1].Value)). Pass -Rotate to replace it with a new one."
}

$OutDir = [IO.Path]::GetFullPath($OutDir)
if ($OutDir.StartsWith($repo.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase) -or $OutDir -ieq $repo) {
    throw "The key must stay outside the repository: $OutDir"
}
$pfxPath = Join-Path $OutDir 'cluehost-driver-signing.pfx'
$cerPath = Join-Path $OutDir 'cluehost-driver-signing.cer'
foreach ($p in @($pfxPath, $cerPath)) {
    if (Test-Path -LiteralPath $p) { throw "$p already exists. Move it away first (it may be the only copy of a key)." }
}
if (-not $SkipSecrets) {
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw 'gh is required (or pass -SkipSecrets).' }
    & gh auth status *> $null
    if ($LASTEXITCODE -ne 0) { throw 'gh is not signed in: run gh auth login first (or pass -SkipSecrets).' }
}

function Read-Password {
    while ($true) {
        $a = Read-Host -AsSecureString 'Password for the PFX (16+ characters, ASCII)'
        $b = Read-Host -AsSecureString 'Again'
        $plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($a))
        $again = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($b))
        if ($plain -cne $again) { Write-Warning 'They differ.'; continue }
        if ($plain.Length -lt 16 -or $plain -notmatch '^[\x21-\x7E]+$') { Write-Warning 'Use 16 or more printable ASCII characters, no spaces.'; continue }
        return $plain
    }
}
$password = if ($PfxPassword) { [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($PfxPassword)) } else { Read-Password }

# The certificate install.ps1 accepts (Assert-LocalGamepadCertificatePolicy): self-issued, not a
# CA, used only for code signing. sign_daily_gamepad.ps1 also wants it valid for 30+ more days.
Add-Type -AssemblyName System.Security
$rsa = [Security.Cryptography.RSA]::Create(3072)
$request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
    $Subject, $rsa, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
$request.CertificateExtensions.Add([Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]::new($false, $false, 0, $true))
$request.CertificateExtensions.Add([Security.Cryptography.X509Certificates.X509KeyUsageExtension]::new(
    [Security.Cryptography.X509Certificates.X509KeyUsageFlags]::DigitalSignature, $true))
$usages = [Security.Cryptography.OidCollection]::new()
[void]$usages.Add([Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.3', 'Code Signing'))
$request.CertificateExtensions.Add([Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]::new($usages, $false))
$request.CertificateExtensions.Add([Security.Cryptography.X509Certificates.X509SubjectKeyIdentifierExtension]::new($request.PublicKey, $false))
$now = [DateTimeOffset]::UtcNow
$certificate = $request.CreateSelfSigned($now.AddMinutes(-10), $now.AddYears($Years))
try {
    $thumbprint = $certificate.Thumbprint.ToUpperInvariant()
    New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
    $pfx = $certificate.Export([Security.Cryptography.X509Certificates.X509ContentType]::Pkcs12, $password)
    [IO.File]::WriteAllBytes($pfxPath, $pfx)
    [IO.File]::WriteAllBytes($cerPath, $certificate.Export([Security.Cryptography.X509Certificates.X509ContentType]::Cert))
    Write-Host "Saved $pfxPath (private key) and $cerPath (public)."

    if (-not $SkipSecrets) {
        # Through stdin, never the command line. UTF-8 without BOM for the native pipe.
        $OutputEncoding = [Text.UTF8Encoding]::new($false)
        [Convert]::ToBase64String($pfx) | & gh secret set CLUEHOST_GAMEPAD_PFX_BASE64 --repo $Repository
        if ($LASTEXITCODE -ne 0) { throw 'gh secret set CLUEHOST_GAMEPAD_PFX_BASE64 failed.' }
        $password | & gh secret set CLUEHOST_GAMEPAD_PFX_PASSWORD --repo $Repository
        if ($LASTEXITCODE -ne 0) { throw 'gh secret set CLUEHOST_GAMEPAD_PFX_PASSWORD failed.' }
        Write-Host "Set the secrets CLUEHOST_GAMEPAD_PFX_BASE64 and CLUEHOST_GAMEPAD_PFX_PASSWORD on $Repository."
    }

    # The pin, keeping the file's own line endings and encoding (ASCII, no BOM).
    $script = [regex]::Replace($script, $pinPattern, "`$pinnedGamepadSignerThumbprint = '$thumbprint'", 1)
    [IO.File]::WriteAllText($pinFile, $script, [Text.UTF8Encoding]::new($false))
} finally {
    $certificate.Dispose()
    $rsa.Dispose()
    $password = $null
}

Write-Host ''
Write-Host "Certificate: $Subject"
Write-Host "Thumbprint:  $thumbprint"
Write-Host ''
Write-Host 'Pinned in src_assets/windows/drivers/vhf-gamepad/install.ps1. Commit that one line:'
Write-Host '  git add src_assets/windows/drivers/vhf-gamepad/install.ps1'
Write-Host "  git commit -m `"build(gamepad): Pin ClueHost's driver signing certificate $thumbprint`""
Write-Host 'Then push it (or open a PR). Builds after that sign the virtual gamepad with this certificate.'
Write-Host "Keep $pfxPath and its password in a password manager and a backup; never commit them."
