#!/usr/bin/env bash
# Installs the local ClueHost build next to the installed Vibepollo/Apollo, without touching it.
#   - binaries and assets: cmake --install build --prefix C:/ClueHost
#   - config: C:/ClueHost/config, created once (own identity, own ports, Clue's encoder settings);
#     apps.json is copied from Apollo so the same apps (e.g. "Clue Bitrate Test") exist.
# ClueHost listens on base port 57989 (Apollo keeps 47989), under the name "ClueHost".
# Usage: tools/clue/install.sh [build-dir=build] [prefix=C:/ClueHost]
set -euo pipefail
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
