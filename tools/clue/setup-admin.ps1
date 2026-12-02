# One-time setup that needs an elevated PowerShell ("Run as administrator").
# Lets ClueHost (C:\ClueHost\sunshine.exe) run next to the installed Vibepollo/Apollo:
#   - inbound firewall rule for ClueHost on the Private profile (the tablet must reach it);
#   - ClueHostService (Manual start): C:\ClueHost\tools\sunshinesvc.exe runs ClueHost as SYSTEM in
#     the user session, like ApolloService does; the virtual display only works from there;
#   - optional: -ManualApollo sets ApolloService to Manual start, so it can be stopped for
#     A/B runs without fighting automatic restarts.
# Nothing here touches C:\Program Files\Apollo or its config.
param(
  [string]$InstallDir = 'C:\ClueHost',
  [switch]$ManualApollo
)
$ErrorActionPreference = 'Stop'

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  throw 'Run this script from an elevated PowerShell (Run as administrator).'
}

$exe = Join-Path $InstallDir 'sunshine.exe'
foreach ($name in 'ClueHost', 'ClueHost WGC helper') {
  Get-NetFirewallRule -DisplayName $name -ErrorAction SilentlyContinue | Remove-NetFirewallRule
}
New-NetFirewallRule -DisplayName 'ClueHost' -Direction Inbound -Action Allow -Profile Private `
  -Program $exe | Out-Null
New-NetFirewallRule -DisplayName 'ClueHost WGC helper' -Direction Inbound -Action Allow -Profile Private `
  -Program (Join-Path $InstallDir 'tools\sunshine_wgc_capture.exe') | Out-Null
Write-Host "Firewall: inbound allowed for $exe (Private)."

$svcExe = Join-Path $InstallDir 'tools\sunshinesvc.exe'
if (-not (Get-Service -Name ClueHostService -ErrorAction SilentlyContinue)) {
  New-Service -Name ClueHostService -DisplayName 'ClueHost Service' -BinaryPathName "`"$svcExe`"" `
    -StartupType Manual -Description 'ClueHost (Clue fork of Vibepollo), side by side with Apollo.' | Out-Null
  Write-Host "Service: ClueHostService -> $svcExe (Manual)."
}

if ($ManualApollo) {
  Set-Service -Name ApolloService -StartupType Manual
  Write-Host 'ApolloService set to Manual start.'
}
