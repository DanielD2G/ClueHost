#!/usr/bin/env bash
# Installs the local ClueHost build next to the installed Vibepollo/Apollo, without touching it.
#   - binaries and assets: cmake --install build --prefix C:/ClueHost
#   - config: C:/ClueHost/config, created once (own identity, own ports, Clue's encoder settings);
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

# The native app and its CLI (ui/, Rust). Built before anything is stopped, so a failed build
# leaves the running host alone.
"$CARGO" build --release --manifest-path "$here/ui/Cargo.toml" -p cluehost-app -p cluehost-client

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
for exe in cluehost-app cluehostctl; do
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
# apps.json also carries the host identity (host_uuid, host_name): drop it so ClueHost gets its own.
[ -f "$cfg/apps.json" ] || grep -vE '^\s*"host_(uuid|name)":' "$apollo_cfg/apps.json" > "$cfg/apps.json"
echo "installed to $prefix (config: $cfg)"
