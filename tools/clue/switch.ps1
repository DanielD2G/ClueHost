# Switches the streaming host between the installed Vibepollo/Apollo service and ClueHost.
# Both share the virtual display driver, so only one runs at a time. Needs an elevated shell
# and tools/clue/setup-admin.ps1 run once (it registers ClueHostService).
# Usage: powershell -File tools/clue/switch.ps1 -To apollo|cluehost
param(
  [Parameter(Mandatory = $true)][ValidateSet('apollo', 'cluehost')][string]$To
)
$ErrorActionPreference = 'Stop'

function Stop-HostService([string]$Name, [string]$ExeDir) {
  if ((Get-Service $Name).Status -ne 'Stopped') {
    Stop-Service $Name -Force
  }
  # The service's sunshine.exe child can outlive the service briefly.
  Get-CimInstance Win32_Process -Filter "name='sunshine.exe'" |
    Where-Object { $_.ExecutablePath -like "$ExeDir\*" } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
}

if ($To -eq 'apollo') {
  Stop-HostService ClueHostService 'C:\ClueHost'
  Start-Service ApolloService
} else {
  Stop-HostService ApolloService 'C:\Program Files\Apollo'
  if ((Get-Service ClueHostService).Status -eq 'Running') { Restart-Service ClueHostService -Force } else { Start-Service ClueHostService }
}
Start-Sleep -Seconds 10
Write-Host "Host: $To"
