<#
.SYNOPSIS
Builds ClueHostSetup-<version>.exe from a CMake build of the host and the Rust workspace in ui/.

.DESCRIPTION
1. Builds the Rust workspace (release) into -RustDir: the desktop app, cluehostctl, the other
   ClueHost tools in the workspace ($optionalExe below), cluehost-setup with the uninstaller's
   metadata (uninstall.exe) and again with the installer's (setup.exe, still without a payload).
   With -RustDir given and no -RustOnly, it uses the binaries already there instead (CI builds
   them in a job of their own, beside the host); with -RustOnly it stops after this step.
2. Stages the install folder: `cmake --install` of the components ClueHost uses (application,
   assets, virtual display driver, virtual gamepad driver), the service wrapper, the Rust
   binaries; then drops what ClueHost doesn't ship (Vibepollo's setup scripts, the Playnite
   plugin and launcher, the legacy SudoVDA driver).
3. Checks the stage has everything an install needs.
4. Zips it (`cluehost-setup --pack`) and adds the zip to a copy of setup.exe as a resource
   (`--embed`): that is ClueHostSetup-<version>.exe, with its SHA-256 next to it. Nothing is
   recompiled.

Run it from a shell that has cargo and cmake (the MSYS2 UCRT64 one used to build the host).
The CMake target `cluehost_setup` runs it with the right paths.

This script is the one way to build the installer: CI calls it, and so does the CMake target.

.OUTPUTS
<OutDir>\ClueHostSetup-<version>.exe, and <OutDir>\ClueHostSetup-<version>.exe.sha256
("<hash>  <file name>").

.EXAMPLE
powershell -ExecutionPolicy Bypass -File packaging\windows\clue-setup\build.ps1 -BuildDir build -Version 0.1.0-rc.1
#>
param(
    # CMake build folder with sunshine.exe and tools\sunshinesvc.exe built.
    [string]$BuildDir = 'build',
    # SemVer (0.1.0, 0.1.0-rc.1, a leading v is dropped): the file name, the installer, Apps & features and the
    # newer/older check on updates. Default: $env:BUILD_VERSION, else the VERSION file at the repo root, else 0.0.0-dev
    # (a dev build, which never blocks or is blocked by that check).
    [string]$Version = '',
    # Where the stage, the payload and the setup go.
    [string]$OutDir = '',
    [string]$Cargo = '',
    [string]$CMake = '',
    # The Rust binaries: built into it (default <OutDir>\rust), or, when given without
    # -RustOnly, taken from it as they are.
    [string]$RustDir = '',
    # Only build the Rust binaries into -RustDir, then stop: no host build folder needed.
    [switch]$RustOnly,
    # Local test builds only: leave the driver packages out (a build tree that never ran the
    # driver refresh can't install them). Such a setup must run with --skip-drivers.
    [switch]$NoDrivers,
    # Don't run the build tree's driver refresh targets first: the caller already did. The CMake
    # target `cluehost_setup` passes it (they are its dependencies; a nested build of the same
    # tree from inside it isn't safe).
    [switch]$NoDriverRefresh
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$prebuiltRust = [bool]$RustDir -and -not $RustOnly
if ($RustOnly) {
    if (-not $RustDir) { throw '-RustOnly needs -RustDir.' }
} else {
    $BuildDir = (Resolve-Path $BuildDir).Path
    if (-not $OutDir) { $OutDir = Join-Path $BuildDir 'cluehost-setup' }
    $OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
    if (-not $RustDir) { $RustDir = Join-Path $OutDir 'rust' }
}
$RustDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($RustDir)
if (-not $Version) { $Version = $env:BUILD_VERSION }
if (-not $Version) {
    $versionFile = Join-Path $repo 'VERSION'
    $Version = if (Test-Path $versionFile) { (Get-Content $versionFile -TotalCount 1).Trim() } else { '0.0.0-dev' }
}
$Version = $Version.Trim().TrimStart('v', 'V')
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$') {
    throw "-Version must be SemVer (0.1.0, 0.1.0-rc.1), not '$Version'"
}
if (-not $Cargo) {
    $Cargo = Get-Command cargo -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
    if (-not $Cargo) { $Cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
}
if (-not $CMake) {
    $CMake = Get-Command cmake -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
    if (-not $CMake) { $CMake = 'C:\msys64\ucrt64\bin\cmake.exe' }
}
$manifest = Join-Path $repo 'ui\Cargo.toml'
$release = Join-Path $repo 'ui\target\release'
$setupName = "ClueHostSetup-$Version.exe"
# Always: the desktop app, its CLI, and the Xbox mode helper (the host offers Xbox mode only
# when cluehost-xbox-mode.exe sits next to sunshine.exe).
$requiredExe = @('cluehost-app', 'cluehostctl', 'cluehost-xbox-mode')
# Other ClueHost tools, shipped next to sunshine.exe once their crates are in the workspace:
# the game library's launcher and optimizer, the app's updater.
$optionalExe = @('cluehost-launch', 'cluehost-optimize', 'cluehost-updater')

function Invoke-Checked([string]$File, [string[]]$Arguments) {
    Write-Host "> $File $($Arguments -join ' ')"
    & $File @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$File exited with $LASTEXITCODE" }
}

# From ui\, so rustup picks the toolchain pinned in ui\rust-toolchain.toml.
function Invoke-Cargo([string[]]$Arguments) {
    Push-Location (Join-Path $repo 'ui')
    try { Invoke-Checked $Cargo (@('build', '--release', '--manifest-path', $manifest) + $Arguments) }
    finally { Pop-Location }
}

# 1. Rust: everything in the workspace, built twice. Only cluehost-setup watches
# CLUEHOST_SETUP_INSTALLER, so the second build relinks it alone (a few seconds). Always
# --workspace, never -p cluehost-setup: built alone, the setup resolves smaller feature sets for
# shared crates (windows-sys and more) and recompiles them and everything above them.
if (-not $prebuiltRust) {
    $env:CLUEHOST_VERSION = $Version
    Remove-Item Env:CLUEHOST_SETUP_INSTALLER -ErrorAction SilentlyContinue
    Invoke-Cargo @('--workspace')
    if (Test-Path $RustDir) { Remove-Item -Recurse -Force $RustDir }
    New-Item -ItemType Directory -Force $RustDir | Out-Null
    foreach ($exe in $requiredExe + $optionalExe) {
        $src = Join-Path $release "$exe.exe"
        if (Test-Path $src) { Copy-Item $src $RustDir }
    }
    Copy-Item (Join-Path $release 'cluehost-setup.exe') (Join-Path $RustDir 'uninstall.exe')
    $env:CLUEHOST_SETUP_INSTALLER = '1'
    try { Invoke-Cargo @('--workspace') }
    finally { Remove-Item Env:CLUEHOST_SETUP_INSTALLER -ErrorAction SilentlyContinue }
    Copy-Item (Join-Path $release 'cluehost-setup.exe') (Join-Path $RustDir 'setup.exe')
}
# The binaries must be this version's, above all when they were built elsewhere.
foreach ($exe in @('setup', 'uninstall', 'cluehost-app')) {
    $file = Join-Path $RustDir "$exe.exe"
    if (-not (Test-Path $file)) { throw "Missing $file" }
    $reported = (Get-Item $file).VersionInfo.ProductVersion
    if ($reported -cne $Version) { throw "$file is version '$reported', not $Version." }
}
if ($RustOnly) {
    Write-Host "Rust binaries for $Version in $RustDir"
    exit 0
}
$stage = Join-Path $OutDir 'stage'
$payload = Join-Path $OutDir 'payload.zip'

# 2. Stage.
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
$components = @('application', 'assets')
if ($NoDrivers) {
    Write-Warning 'NoDrivers: this setup carries no driver packages. Test builds only.'
} else {
    $components += 'virtual_display_driver', 'virtual_gamepad_driver'
    if (-not $NoDriverRefresh) {
        # The driver payload, prepared exactly as for the MSI (nothing is installed here): the
        # pinned display driver and its x64 Vulkan layer, the x86 layer built from the pinned
        # source (MSVC x86), and the VHF gamepad package (signed by sign-gamepad.ps1 when the
        # build was configured with it). `cmake --install` copies what these leave in src_assets.
        $refresh = @('refresh_sunshine_virtual_display_driver_assets')
        # The gamepad target exists only in a build configured to bundle it.
        $cache = Get-Content -Raw (Join-Path $BuildDir 'CMakeCache.txt')
        if ($cache -match '(?m)^SUNSHINE_BUNDLE_VHF_GAMEPAD_DRIVER:BOOL=(ON|TRUE|1|YES)\s*$') {
            $refresh += 'refresh_sunshine_virtual_gamepad_driver_assets'
        }
        Invoke-Checked $CMake (@('--build', $BuildDir, '--target') + $refresh)
    }
}
foreach ($component in $components) {
    # A component the build doesn't have (the gamepad driver without its package) installs nothing.
    Invoke-Checked $CMake @('--install', $BuildDir, '--prefix', $stage, '--component', $component)
}
New-Item -ItemType Directory -Force (Join-Path $stage 'tools') | Out-Null
Copy-Item (Join-Path $BuildDir 'tools\sunshinesvc.exe') (Join-Path $stage 'tools\sunshinesvc.exe')
foreach ($exe in $requiredExe + $optionalExe) {
    $src = Join-Path $RustDir "$exe.exe"
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $stage "$exe.exe")
        Write-Host "shipping $exe.exe"
    } elseif ($exe -in $requiredExe) {
        throw "Missing $src"
    }
}
Copy-Item (Join-Path $RustDir 'uninstall.exe') (Join-Path $stage 'uninstall.exe') -Force
if ((Get-Item (Join-Path $stage 'uninstall.exe')).Length -gt 30MB) { throw 'uninstall.exe carries a payload' }

# Not shipped: Vibepollo's MSI scripts (service, PATH, migration), the Playnite plugin and its
# launcher (ClueHost's library is its own), the SudoVDA rollback driver, the CLI diagnostics.
foreach ($rel in 'scripts', 'plugins', 'drivers\sudovda', 'tools\playnite-launcher.exe',
                 'tools\audio-info.exe', 'tools\dxgi-info.exe', 'config') {
    $path = Join-Path $stage $rel
    if (Test-Path $path) { Remove-Item -Recurse -Force $path; Write-Host "dropped $rel" }
}

# 3. Check.
$required = @(
    'sunshine.exe', 'zlib1.dll', 'tools\sunshinesvc.exe', 'tools\sunshine_wgc_capture.exe',
    'cluehost-app.exe', 'cluehostctl.exe', 'cluehost-xbox-mode.exe', 'uninstall.exe',
    'assets\shaders', 'drivers\install-bundled-drivers.ps1', 'drivers\driver-inventory.ps1',
    'drivers\vhf-gamepad\cleanup.ps1'
)
if (-not $NoDrivers) {
    # ClueHost needs no Vibepollo: every driver it uses ships here. The virtual display driver
    # with the Vulkan HDR layer for 64-bit and 32-bit games (the x86 one is built by the
    # driver refresh target, which the CMake target `cluehost_setup` runs first), and the VHF
    # gamepad, which also carries keyboard and mouse (configure with
    # -DSUNSHINE_BUNDLE_VHF_GAMEPAD_DRIVER=ON and the pinned package, as CI does).
    $required += @(
        'drivers\sunshine\install.ps1', 'drivers\sunshine\SunshineVirtualDisplayDriver.inf',
        'drivers\sunshine\SunshineVirtualDisplayDriver.cat',
        'drivers\sunshine\vulkan-layer\VkLayer_sunshine_hdr.dll', 'drivers\sunshine\vulkan-layer\VkLayer_sunshine_hdr.json',
        'drivers\sunshine\vulkan-layer\VkLayer_sunshine_hdr_x86.dll', 'drivers\sunshine\vulkan-layer\VkLayer_sunshine_hdr_x86.json',
        'drivers\vhf-gamepad\install.ps1', 'drivers\vhf-gamepad\manifest.json', 'drivers\vhf-gamepad\release-lock.json',
        'drivers\vhf-gamepad\driver\VibeshineVhfGamepad.inf', 'drivers\vhf-gamepad\driver\VibeshineVhfGamepad.cat',
        'drivers\vhf-gamepad\tools\VibeshineVhfGamepadDeviceSetup.exe'
    )
}
$missing = @($required | Where-Object { -not (Test-Path (Join-Path $stage $_)) })
if ($missing) { throw "The stage is missing: $($missing -join ', ')" }

# Who signed each driver catalog, for the installer: it shows the certificates installing
# trusts, and notes which stores had them before, so the uninstaller can undo only what it did
# (ui/cluehost-setup/src/certs.rs). One line each: <package>|<thumbprint>|<subject>|<1 if self-signed>.
if (-not $NoDrivers) {
    $signers = foreach ($package in @(
            @{ Name = 'display'; Catalog = 'drivers\sunshine\SunshineVirtualDisplayDriver.cat' },
            @{ Name = 'gamepad'; Catalog = 'drivers\vhf-gamepad\driver\VibeshineVhfGamepad.cat' })) {
        $signer = (Get-AuthenticodeSignature -LiteralPath (Join-Path $stage $package.Catalog)).SignerCertificate
        if ($null -ne $signer -and $package.Name -eq 'gamepad' -and $signer.Subject -eq $signer.Issuer) {
            # Self-signed: its install.ps1 trusts only the thumbprint pinned in it
            # (sign-gamepad.ps1, tools/clue/new-signing-cert.ps1). Another would never install.
            $script = Get-Content -Raw -LiteralPath (Join-Path $stage 'drivers\vhf-gamepad\install.ps1')
            $pin = [regex]::Match($script, "(?m)^\`$pinnedGamepadSignerThumbprint = '([0-9A-Fa-f]{40})'").Groups[1].Value
            if ($signer.Thumbprint -ine $pin) {
                throw "$($package.Catalog) is signed by $($signer.Thumbprint), not the certificate pinned in its install.ps1 ('$pin')."
            }
        }
        if ($null -ne $signer) {
            "$($package.Name)|$($signer.Thumbprint)|$($signer.Subject)|$([int]($signer.Subject -eq $signer.Issuer))"
            Write-Host "$($package.Name) driver signed by $($signer.Subject) ($($signer.Thumbprint))"
        } elseif ($package.Name -eq 'display') {
            throw "$($package.Catalog) isn't signed: ClueHost can't stream without the virtual display driver."
        } else {
            # The pinned VHF producer release is unsigned by design: whoever packages it signs it.
            # Unsigned, Windows won't install it; the installer says so and leaves it out.
            Write-Warning "$($package.Catalog) isn't signed: this setup can't install the virtual gamepad (controllers)."
            "$($package.Name)|unsigned||"
        }
    }
    Set-Content -Path (Join-Path $stage 'drivers\signers.txt') -Value $signers -Encoding ascii
}

# 4. Pack, then add the zip to a copy of the installer build. A copy runs the build tools, so
# the file being changed is never the one running.
$tool = Join-Path $OutDir 'cluehost-pack.exe'
Copy-Item (Join-Path $RustDir 'setup.exe') $tool -Force
function Invoke-SetupTool([string[]]$Arguments) {
    $quoted = $Arguments | ForEach-Object { "`"$_`"" }
    $proc = Start-Process -FilePath $tool -ArgumentList $quoted -Wait -PassThru -NoNewWindow
    if ($proc.ExitCode -ne 0) { throw "cluehost-setup $($Arguments[0]) failed ($($proc.ExitCode))" }
}
$setup = Join-Path $OutDir $setupName
Invoke-SetupTool @('--pack', $stage, $payload)
Copy-Item (Join-Path $RustDir 'setup.exe') $setup -Force
Invoke-SetupTool @('--embed', $payload, $setup)
Invoke-SetupTool @('--check-payload', $setup)
Remove-Item $tool
$hash = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLowerInvariant()
Set-Content -Path "$setup.sha256" -Value "$hash  $setupName" -Encoding ascii -NoNewline

$mb = [math]::Round((Get-Item $setup).Length / 1MB, 1)
Write-Host "Built $setup ($mb MB, sha256 $hash)"
