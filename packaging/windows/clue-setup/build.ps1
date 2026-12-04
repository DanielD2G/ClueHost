<#
.SYNOPSIS
Builds ClueHostSetup-<version>.exe from a CMake build of the host and the Rust workspace in ui/.

.DESCRIPTION
1. Builds the Rust workspace (release): the desktop app, cluehostctl, any other ClueHost tool
   in the workspace (cluehost-xbox-mode once it lands) and cluehost-setup without a payload,
   which ships as uninstall.exe.
2. Stages the install folder: `cmake --install` of the components ClueHost uses (application,
   assets, virtual display driver, virtual gamepad driver), the service wrapper, the Rust
   binaries; then drops what ClueHost doesn't ship (Vibepollo's setup scripts, the Playnite
   plugin and launcher, the legacy SudoVDA driver).
3. Checks the stage has everything an install needs.
4. Zips it (`cluehost-setup --pack`) and builds cluehost-setup again with the zip compiled
   in: that is ClueHostSetup-<version>.exe, with its SHA-256 next to it.

Run it from a shell that has cargo and cmake (the MSYS2 UCRT64 one used to build the host).
The CMake target `cluehost_setup` runs it with the right paths.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File packaging\windows\clue-setup\build.ps1 -BuildDir build -Version 2026.12.4
#>
param(
    # CMake build folder with sunshine.exe and tools\sunshinesvc.exe built.
    [string]$BuildDir = 'build',
    # Version shown in the installer and Apps & features. Default: yyyy.M.d of today.
    [string]$Version = '',
    # Where the stage, the payload and the setup go.
    [string]$OutDir = '',
    [string]$Cargo = '',
    [string]$CMake = '',
    # Reuse the Rust binaries already in ui\target\release (CI builds them in a step before).
    [switch]$SkipRustBuild,
    # Local test builds only: leave the driver packages out (a build tree that never ran the
    # driver refresh can't install them). Such a setup must run with --skip-drivers.
    [switch]$NoDrivers
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$BuildDir = (Resolve-Path $BuildDir).Path
if (-not $OutDir) { $OutDir = Join-Path $BuildDir 'cluehost-setup' }
if (-not $Version) { $Version = (Get-Date).ToString('yyyy.M.d') }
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
$stage = Join-Path $OutDir 'stage'
$payload = Join-Path $OutDir 'payload.zip'
$setupName = "ClueHostSetup-$Version.exe"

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

# 1. Rust: everything in the workspace, the setup without a payload (it becomes uninstall.exe).
$env:CLUEHOST_VERSION = $Version
Remove-Item Env:CLUEHOST_SETUP_PAYLOAD -ErrorAction SilentlyContinue
if (-not $SkipRustBuild) {
    Invoke-Cargo @('--workspace')
}
# Always: a previous run left the setup with its payload in target\release, and uninstall.exe
# must not carry one (a few seconds when nothing changed).
Invoke-Cargo @('-p', 'cluehost-setup')

# 2. Stage.
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
$components = @('application', 'assets')
if ($NoDrivers) {
    Write-Warning 'NoDrivers: this setup carries no driver packages. Test builds only.'
} else {
    $components += 'virtual_display_driver', 'virtual_gamepad_driver'
}
foreach ($component in $components) {
    # A component the build doesn't have (the gamepad driver without its package) installs nothing.
    Invoke-Checked $CMake @('--install', $BuildDir, '--prefix', $stage, '--component', $component)
}
New-Item -ItemType Directory -Force (Join-Path $stage 'tools') | Out-Null
Copy-Item (Join-Path $BuildDir 'tools\sunshinesvc.exe') (Join-Path $stage 'tools\sunshinesvc.exe')
# The desktop app, its CLI, and the other ClueHost tools when the workspace has them.
foreach ($exe in 'cluehost-app', 'cluehostctl', 'cluehost-xbox-mode', 'cluehost-updater') {
    $src = Join-Path $release "$exe.exe"
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $stage "$exe.exe")
    } elseif ($exe -in 'cluehost-app', 'cluehostctl') {
        throw "Missing $src"
    }
}
Copy-Item (Join-Path $release 'cluehost-setup.exe') (Join-Path $stage 'uninstall.exe') -Force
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
    'cluehost-app.exe', 'cluehostctl.exe', 'uninstall.exe',
    'assets\shaders', 'drivers\install-bundled-drivers.ps1', 'drivers\driver-inventory.ps1',
    'drivers\vhf-gamepad\cleanup.ps1'
)
if (-not $NoDrivers) {
    $required += 'drivers\sunshine\install.ps1', 'drivers\sunshine\SunshineVirtualDisplayDriver.inf'
}
$missing = @($required | Where-Object { -not (Test-Path (Join-Path $stage $_)) })
if ($missing) { throw "The stage is missing: $($missing -join ', ')" }
if (-not $NoDrivers -and -not (Test-Path (Join-Path $stage 'drivers\vhf-gamepad\install.ps1'))) {
    Write-Warning 'No virtual gamepad driver package in this build (configure with -DSUNSHINE_BUNDLE_VHF_GAMEPAD_DRIVER=ON). The installer will skip it.'
}

# 4. Pack, then build the setup with the payload compiled in.
$packer = Join-Path $OutDir 'cluehost-pack.exe'
Copy-Item (Join-Path $release 'cluehost-setup.exe') $packer -Force
$proc = Start-Process -FilePath $packer -ArgumentList @('--pack', "`"$stage`"", "`"$payload`"") -Wait -PassThru -NoNewWindow
if ($proc.ExitCode -ne 0) { throw "packing the payload failed ($($proc.ExitCode))" }
Remove-Item $packer
$env:CLUEHOST_SETUP_PAYLOAD = $payload
try {
    Invoke-Cargo @('-p', 'cluehost-setup')
} finally {
    Remove-Item Env:CLUEHOST_SETUP_PAYLOAD -ErrorAction SilentlyContinue
}
$setup = Join-Path $OutDir $setupName
Copy-Item (Join-Path $release 'cluehost-setup.exe') $setup -Force
$hash = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLowerInvariant()
Set-Content -Path "$setup.sha256" -Value "$hash  $setupName" -Encoding ascii -NoNewline

$mb = [math]::Round((Get-Item $setup).Length / 1MB, 1)
Write-Host "Built $setup ($mb MB, sha256 $hash)"
