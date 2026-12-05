#!/usr/bin/env bash
# Installs the local ClueHost build next to the installed Vibepollo/Apollo, without touching it.
#   - binaries and assets: cmake --install build --prefix C:/ClueHost
#   - config: C:/ClueHost/config, created once (own identity, own ports, Clue's encoder settings);
#     an existing one only gets missing keys ClueHost needs (system_tray = disabled) appended;
#     apps.json is copied from Apollo so the same apps (e.g. "Clue Bitrate Test") exist.
# ClueHost listens on base port 57989 (Apollo keeps 47989), under the name "ClueHost".
# Usage: tools/clue/install.sh [build-dir=build] [prefix=C:/ClueHost]
set -euo pipefail

# The install folder is writable only by Administrators and SYSTEM (the service runs these
# binaries as SYSTEM), so copying into it needs an elevated shell.
if ! net session >/dev/null 2>&1; then
  echo "Run this from an elevated MSYS2 UCRT64 shell (Run as administrator), or install with ClueHostSetup.exe." >&2
  exit 1
fi

here="$(cd "$(dirname "$0")/../.." && pwd)"
build="${1:-$here/build}"
prefix="${2:-C:/ClueHost}"
apollo_cfg="/c/Program Files/Apollo/config"
CMAKE="${CMAKE:-/c/msys64/ucrt64/bin/cmake.exe}"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo.exe}"

# The native app, its CLI and the Xbox mode helper (ui/, Rust). Built before anything is stopped,
# so a failed build leaves the running host alone.
"$CARGO" build --release --manifest-path "$here/ui/Cargo.toml" -p cluehost-app -p cluehost-client -p cluehost-xbox-mode

# A running ClueHost (or a helper it left behind) locks its executables.
powershell -NoProfile -Command "if ((Get-Service ClueHostService -ErrorAction SilentlyContinue).Status -eq 'Running') { Stop-Service ClueHostService -Force }; Get-CimInstance Win32_Process | Where-Object { \$_.ExecutablePath -like '$(cygpath -w "$prefix")\\*' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force }" || true

# Only what a side-by-side run needs: drivers stay those of the installed Apollo.
for component in application assets; do
  "$CMAKE" --install "$build" --prefix "$prefix" --component "$component" >/dev/null
done
# The service wrapper runs ClueHost as SYSTEM in the user session, like ApolloService does for
# Vibepollo; the virtual display driver is only managed correctly from there.
mkdir -p "$prefix/tools"
cp "$build/tools/sunshinesvc.exe" "$prefix/tools/sunshinesvc.exe"
# The app lives in the prefix too, so the stop above (any process under it) also frees it.
# cluehost-xbox-mode sits next to sunshine.exe, where the host looks for it to offer Xbox mode.
for exe in cluehost-app cluehostctl cluehost-xbox-mode; do
  cp "$here/ui/target/release/$exe.exe" "$prefix/$exe.exe"
done
cfg="$prefix/config"
mkdir -p "$cfg"
# Lock the folder down: no inheritance from C:\ (Authenticated Users can modify there); SYSTEM and
# Administrators full control, Users read and run; the host's keys for SYSTEM and Administrators only.
# Same as ClueHostSetup.exe and setup-admin.ps1.
icacls="$(cygpath -u "$SYSTEMROOT")/System32/icacls.exe"
MSYS2_ARG_CONV_EXCL='*' "$icacls" "$(cygpath -w "$prefix")" /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:(OI)(CI)RX' /Q >/dev/null
if [ -d "$cfg/credentials" ]; then
  MSYS2_ARG_CONV_EXCL='*' "$icacls" "$(cygpath -w "$cfg/credentials")" /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' /Q >/dev/null
fi
if [ ! -f "$cfg/sunshine.conf" ]; then
  cat > "$cfg/sunshine.conf" <<'EOF'
# ClueHost: same capture/encoder settings as the measured Vibepollo setup, own name and ports.
sunshine_name = ClueHost
port = 57989
capture = ddx
av1_mode = 3
nvenc_split_encode = enabled
nvenc_twopass = disabled
dd_use_sunshine_virtual_display_driver = enabled
playnite_enabled = false
# Same level as the canary Vibepollo builds, so the per-stage pipeline loggers are on
min_log_level = debug
steam_enabled = false
EOF
fi
# Keys ClueHost needs that an older config may lack: appended only when the key is missing, so
# whatever the user set stays as it is.
ensure_key() { # key value comment
  local conf="$cfg/sunshine.conf"
  if ! grep -qE "^[[:space:]]*$1[[:space:]]*=" "$conf"; then
    # Keep the last line intact if the file doesn't end in a newline.
    [ -z "$(tail -c1 "$conf")" ] || echo >> "$conf"
    printf '%s\n%s = %s\n' "$3" "$1" "$2" >> "$conf"
  fi
}
# New configs get it here too.
ensure_key system_tray disabled "# The desktop app (cluehost-app) owns the tray icon; the host's own would be a second one."
# VHF virtual gamepad (gamepads and VHF keyboard/mouse). The build doesn't bundle its package
# (SUNSHINE_BUNDLE_VHF_GAMEPAD_DRIVER=OFF), so it comes from an installed Vibepollo when there is
# one, or stays from an earlier copy in the prefix. install.ps1 stages the driver when it is missing
# or older; the setup tool then creates the root device if it isn't there (uninstalling Vibepollo
# removes the device but keeps the staged driver). Needs an elevated shell; skipped with a warning
# otherwise.
vhf="$prefix/drivers/vhf-gamepad"
if [ ! -f "$vhf/driver/VibeshineVhfGamepad.inf" ] && [ -f "/c/Program Files/Apollo/drivers/vhf-gamepad/driver/VibeshineVhfGamepad.inf" ]; then
  cp -rn "/c/Program Files/Apollo/drivers/vhf-gamepad/." "$vhf/"
fi
vhf_w="$(cygpath -w "$vhf")"
powershell -NoProfile -ExecutionPolicy Bypass -Command "
  \$d = '$vhf_w'
  if (-not (Test-Path (Join-Path \$d 'driver\VibeshineVhfGamepad.inf'))) {
    Write-Warning 'VHF gamepad package not found; gamepads fall back to ViGEm.'; exit 0
  }
  \$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not \$admin) { Write-Warning 'Not elevated: VHF gamepad driver not checked.'; exit 0 }
  & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path \$d 'install.ps1') -InstallerBestEffort | Out-Host
  if (-not (Get-PnpDevice -PresentOnly -InstanceId 'ROOT\VIBESHINEVIRTUALGAMEPAD\*' -ErrorAction SilentlyContinue)) {
    & (Join-Path \$d 'tools\VibeshineVhfGamepadDeviceSetup.exe') install --inf (Join-Path \$d 'driver\VibeshineVhfGamepad.inf') | Out-Host
    if (\$LASTEXITCODE -ne 0) { Write-Warning \"VHF gamepad device setup failed (exit \$LASTEXITCODE).\" }
  }
" || true
# The app is how the user reaches ClueHost: a Start menu shortcut, and a per-user logon entry
# that starts it in the tray only (the window opens from the icon or on a pairing request).
app_w="$(cygpath -w "$prefix/cluehost-app.exe")"
powershell -NoProfile -Command "
  \$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'ClueHost.lnk'
  \$s = (New-Object -ComObject WScript.Shell).CreateShortcut(\$lnk)
  \$s.TargetPath = '$app_w'; \$s.WorkingDirectory = '$(cygpath -w "$prefix")'; \$s.Description = 'ClueHost'
  \$s.Save()
  Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name ClueHost -Value '\"$app_w\" --background'
"
# apps.json also carries the host identity (host_uuid, host_name): drop it so ClueHost gets its own.
# Without an installed Vibepollo there is nothing to copy; the host then creates its own.
if [ ! -f "$cfg/apps.json" ] && [ -f "$apollo_cfg/apps.json" ]; then
  grep -vE '^\s*"host_(uuid|name)":' "$apollo_cfg/apps.json" > "$cfg/apps.json"
fi
echo "installed to $prefix (config: $cfg)"
