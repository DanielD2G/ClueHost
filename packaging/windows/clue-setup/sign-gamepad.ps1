<#
.SYNOPSIS
Signs the pinned VHF gamepad package with ClueHost's own code-signing certificate.

.DESCRIPTION
The producer (Nonary/libvirtualgamepad, pinned release) ships the package unsigned on purpose:
whoever packages it signs it. This signs its catalog and device setup tool with ClueHost's
self-signed certificate, through the same verified pipeline as the upstream nightly
(sign-vhf-package.ps1, a copy of its scripts/sign_daily_gamepad.ps1): exact producer hashes in, catalog membership and signer
identity checked out. Nothing is added to any certificate store.

The certificate must be the one whose thumbprint is pinned in
src_assets/windows/drivers/vhf-gamepad/install.ps1 ($pinnedGamepadSignerThumbprint): that script
trusts only that signer on install. tools/clue/new-signing-cert.ps1 creates it.

Where the private key comes from, first found:
  -PfxPath <file>                         a local build; password from CLUEHOST_GAMEPAD_PFX_PASSWORD
                                          or asked for
  CLUEHOST_GAMEPAD_PFX_BASE64 + _PASSWORD CI, from the repository secrets of the same names

Without a pinned thumbprint or without the key, it warns and changes nothing: the gamepad stays
unsigned, and ClueHostSetup.exe then says controllers won't work instead of installing it. A key
that is there but doesn't match the pin, or a package that fails verification, is an error.

On success the signed package is in -OutRoot. With GITHUB_ENV set (CI), it also writes
VHF_PACKAGE_ROOT=<OutRoot> and CLUEHOST_GAMEPAD_SIGNED=true there; the build then needs
-DSUNSHINE_ALLOW_LOCAL_VHF_GAMEPAD_TEST_PACKAGE=ON (a package signed by a self-signed
certificate that ships next to it).

.EXAMPLE
# CI, after the producer package is verified into $env:VHF_PACKAGE_ROOT:
.\packaging\windows\clue-setup\sign-gamepad.ps1

.EXAMPLE
# A local build:
.\packaging\windows\clue-setup\sign-gamepad.ps1 -SourceRoot C:\vhf\producer -OutRoot C:\vhf\signed -PfxPath D:\keys\cluehost-driver-signing.pfx
#>
[CmdletBinding()]
param(
    [string]$SourceRoot = $env:VHF_PACKAGE_ROOT,
    [string]$OutRoot,
    [string]$PfxPath,
    [string]$GitHubEnv = $env:GITHUB_ENV,
    # Only for tests: read the pin from this file instead of the repository's install.ps1.
    [string]$PinSource
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path

function Write-Skip([string]$Message) {
    # A visible warning in GitHub Actions, a plain one elsewhere. Not a failure: forks and builds
    # before the certificate exists build without a signed gamepad.
    if ($env:GITHUB_ACTIONS -eq 'true') { Write-Host "::warning title=Gamepad driver not signed::$Message" }
    else { Write-Warning $Message }
}

# The thumbprint install.ps1 trusts. Read from the script itself so the two can't disagree.
if (-not $PinSource) { $PinSource = Join-Path $repo 'src_assets\windows\drivers\vhf-gamepad\install.ps1' }
$pinLine = Select-String -LiteralPath $PinSource -Pattern "^\`$pinnedGamepadSignerThumbprint = '([0-9A-Fa-f]{40})?'\s*$" | Select-Object -First 1
if ($null -eq $pinLine) { throw "No `$pinnedGamepadSignerThumbprint line in $PinSource." }
$pin = $pinLine.Matches[0].Groups[1].Value.ToUpperInvariant()
if (-not $pin) {
    Write-Skip "ClueHost's driver signing certificate isn't pinned yet (tools/clue/new-signing-cert.ps1), so the virtual gamepad stays unsigned and the installer won't install it."
    return
}

$fromSecret = -not $PfxPath
if ($fromSecret -and (-not $env:CLUEHOST_GAMEPAD_PFX_BASE64 -or -not $env:CLUEHOST_GAMEPAD_PFX_PASSWORD)) {
    Write-Skip "The CLUEHOST_GAMEPAD_PFX_BASE64 and CLUEHOST_GAMEPAD_PFX_PASSWORD secrets aren't available, so the virtual gamepad stays unsigned and the installer won't install it."
    return
}
if ([string]::IsNullOrWhiteSpace($SourceRoot)) { throw 'SourceRoot (or VHF_PACKAGE_ROOT): the verified producer package is required.' }
if (-not $OutRoot) {
    $temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
    $OutRoot = Join-Path $temp ('cluehost-vhf-signed-' + [Guid]::NewGuid().ToString('N'))
}

# The PFX from its base64 secret. A secret set through a pipe may carry a BOM and line breaks,
# and certutil -encode adds -----BEGIN/END----- lines: none of that is key material.
function ConvertFrom-PfxSecret([string]$Value) {
    $text = [regex]::Replace($Value, '(?m)^-----(BEGIN|END)[^\r\n]*-----\s*$', '')
    $text = [regex]::Replace($text, '\s', '').Replace([string][char]0xFEFF, '')
    $bad = @($text.ToCharArray() | Where-Object { $_ -notmatch '[A-Za-z0-9+/=]' } | Sort-Object -Unique | ForEach-Object { 'U+{0:X4}' -f [int]$_ })
    if ($bad.Count -or $text.Length % 4 -ne 0) {
        # Which characters are wrong and how long it is: enough to fix the secret, nothing of the key.
        throw "CLUEHOST_GAMEPAD_PFX_BASE64 isn't base64 ($($text.Length) characters after removing whitespace$(if ($bad.Count) { '; not base64: ' + ($bad -join ' ') })). Set it again with tools/clue/new-signing-cert.ps1's command, or: [Convert]::ToBase64String([IO.File]::ReadAllBytes('<pfx>')) | gh secret set CLUEHOST_GAMEPAD_PFX_BASE64"
    }
    return [Convert]::FromBase64String($text)
}

# A secret set through a pipe may keep a BOM and its trailing newline; a password has neither.
$password = "$env:CLUEHOST_GAMEPAD_PFX_PASSWORD".TrimStart([char]0xFEFF).TrimEnd("`r", "`n")
if (-not $fromSecret -and -not $password) {
    $secure = Read-Host -AsSecureString "Password for $PfxPath"
    $password = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure))
}
$tempPfx = $null
try {
    if ($fromSecret) {
        $dir = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
        $tempPfx = Join-Path $dir ('cluehost-gamepad-' + [Guid]::NewGuid().ToString('N') + '.pfx')
        [IO.File]::WriteAllBytes($tempPfx, (ConvertFrom-PfxSecret $env:CLUEHOST_GAMEPAD_PFX_BASE64))
        $PfxPath = $tempPfx
    }
    # sign-vhf-package.ps1 reads the password from this variable, never the command line.
    $env:DAILY_GAMEPAD_PFX_PASSWORD = $password
    & (Join-Path $PSScriptRoot 'sign-vhf-package.ps1') -SourceRoot $SourceRoot -OutRoot $OutRoot -PfxPath $PfxPath -ExpectedSignerThumbprint $pin
} finally {
    Remove-Item Env:DAILY_GAMEPAD_PFX_PASSWORD, Env:CLUEHOST_GAMEPAD_PFX_BASE64, Env:CLUEHOST_GAMEPAD_PFX_PASSWORD -ErrorAction SilentlyContinue
    if ($tempPfx -and (Test-Path -LiteralPath $tempPfx)) { Remove-Item -LiteralPath $tempPfx -Force }
    $password = $null
}

Write-Host "Signed the virtual gamepad package with ClueHost's certificate $pin into $OutRoot."
if ($GitHubEnv) {
    # No BOM: Windows PowerShell's -Encoding utf8 would put one before the first variable.
    [IO.File]::AppendAllText($GitHubEnv, "VHF_PACKAGE_ROOT=$OutRoot`nCLUEHOST_GAMEPAD_SIGNED=true`n", [Text.UTF8Encoding]::new($false))
}
