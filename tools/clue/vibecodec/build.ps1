[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Codec,
    [string]$Output = (Join-Path $PSScriptRoot '..\..\..\build'),
    [switch]$SkipCodecBuild,
    [switch]$SoftwareTest
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$Codec = (Resolve-Path -LiteralPath $Codec).Path
$compiler = 'C:\msys64\ucrt64\bin\g++.exe'
$previousPath = $env:PATH
try {
    $env:PATH = "C:\msys64\ucrt64\bin;$previousPath"
    if (!$SkipCodecBuild) {
        & "$Codec\tools\build-vbc2.ps1"
        if ($LASTEXITCODE) { throw 'VibeCodec build failed' }
    }
    $dest = Join-Path $Output 'vibecodec'
    New-Item -ItemType Directory -Force "$dest\shaders" | Out-Null
    Get-ChildItem "$Codec\build\shaders" -Filter '*.spv' | Copy-Item -Destination "$dest\shaders"
    $flags = @('-std=c++20', '-O2', '-DNOMINMAX', '-DWIN32_LEAN_AND_MEAN', '-static',
        "-I$root", "-I$Codec\compute", "-I$Codec\include", "-I$Codec\build\vk\ucrt64\include")
    $libs = @("$Codec\build\libvbc2_codec.a", "$Codec\build\vk\ucrt64\lib\libvulkan-1.dll.a", '-ld3d11')
    & $compiler @flags -shared "$PSScriptRoot\bridge.cpp" @libs -ld3dcompiler -o "$dest\vbc2host.dll"
    if ($LASTEXITCODE) { throw 'Adapter compilation failed' }
    & $compiler @flags "$PSScriptRoot\smoke.cpp" @libs -o "$Output\vbc2-smoke.exe"
    if ($LASTEXITCODE) { throw 'D3D11 smoke test compilation failed' }
    if ($SoftwareTest) {
        if (!$env:VK_DRIVER_FILES -or !$env:VBC_CPU_TEST) { throw 'Set the CPU Vulkan driver first' }
        & "$Output\vbc2-smoke.exe" --software
    } else {
        & "$Output\vbc2-smoke.exe"
    }
    if ($LASTEXITCODE) { throw 'VBC2 GPU smoke test failed' }
    Write-Host "Place the complete $dest directory next to the test host executable."
} finally {
    $env:PATH = $previousPath
}
