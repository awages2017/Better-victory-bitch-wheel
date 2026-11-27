#!/usr/bin/env bash
# victory-linux.sh: run VIctory (your own Xbox Series dump) on Linux / CachyOS
# through Proton, with DLSS Super Resolution, Reflex and frame generation on
# RTX 20/30 cards via DLSS Unlocked (OptiScaler + dlssg_sm86).
#
#   victory-linux.sh check                 what is installed, what is missing
#   victory-linux.sh build                 build victory.exe here (cargo-xwin) and install it
#   victory-linux.sh install <victory.exe> install a victory.exe you built or downloaded
#   victory-linux.sh unlock [tag|zip]      fetch (or take a downloaded zip) + install DLSS Unlocked, pinned by SHA-256
#   victory-linux.sh game <path>           remember the path of your game_scarlett_master.exe
#   victory-linux.sh steam                 print what to put into Steam (non-Steam game)
#   victory-linux.sh run [victory play options...]   start it without Steam (umu-run)
#   victory-linux.sh warm                  pre-translate shaders (umu-run)
#
# Nothing here touches your dump folder. Everything lives in $VICTORY_HOME
# (default ~/.local/share/victory-linux). No game files, no NVIDIA/AMD/Intel
# binaries are part of this repository: DLSS Unlocked's release (which carries
# NVIDIA's Streamline) is downloaded from its GitHub releases by `unlock`.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VICTORY_HOME="${VICTORY_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/victory-linux}"
BIN="$VICTORY_HOME/bin"                 # victory.exe + dxgi.dll + OptiScaler/
CONF="$VICTORY_HOME/config"             # GAME_EXE=...
LOCK="$VICTORY_HOME/dlss-unlocked.lock" # tag + sha256 of the zip installed
PFX="${WINEPREFIX:-$VICTORY_HOME/pfx}"  # Wine prefix for `run` (Steam uses its own)
UNLOCKED_REPO="ShyVortex/dlss-unlocked"

# Defaults for an RTX 3060 12 GB / 24 GB RAM / 6-core CPU (see docs/linux.md).
DEFAULT_PLAY_ARGS=(--res 1440 --dlss quality --framegen 2 --fps 1000)

c_ok() { printf '  \e[32mok\e[0m   %s\n' "$*"; }
c_no() { printf '  \e[31mmissing\e[0m %s\n' "$*"; }
c_warn() { printf '  \e[33mwarn\e[0m %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

load_conf() { [[ -f "$CONF" ]] && source "$CONF"; GAME_EXE="${GAME_EXE:-}"; }

# A Linux path as Wine sees it (Z: is / in every Proton prefix).
winpath() { local p; p="$(realpath -m "$1")"; printf 'Z:%s' "${p//\//\\}"; }

unlocked_installed() { [[ -f "$BIN/dxgi.dll" && -d "$BIN/OptiScaler" ]]; }

# Streamline inside DLSS Unlocked's OptiScaler folder (where its install puts it).
streamline_dir() {
    local d
    for d in "$BIN/OptiScaler/streamline" "$BIN/OptiScaler/Streamline"; do
        [[ -f "$d/sl.interposer.dll" ]] && { printf '%s' "$d"; return 0; }
    done
    d="$(find "$BIN/OptiScaler" -maxdepth 3 -iname sl.interposer.dll -printf '%h\n' 2>/dev/null | head -n1)"
    [[ -n "$d" ]] && printf '%s' "$d"
}

# Environment both Steam and `run` need.
launch_env() {
    local env=(PROTON_ENABLE_NVAPI=1)
    if unlocked_installed; then
        # OptiScaler is loaded as dxgi.dll beside victory.exe; dlssg_sm86 needs CUDA.
        env+=('WINEDLLOVERRIDES=dxgi=n,b' PROTON_NVIDIA_NVCUDA=1)
        local sl; sl="$(streamline_dir || true)"
        [[ -n "$sl" ]] && env+=("VICTORY_STREAMLINE_DIR=$(winpath "$sl")")
    fi
    # WinVerifyTrust cannot check NVIDIA's chain under Wine (victory also defaults this under Wine).
    env+=(VICTORY_SL_VERIFY=0)
    printf '%s\n' "${env[@]}"
}

play_args() {
    load_conf
    [[ -n "$GAME_EXE" ]] || die "no game set: run '$0 game /path/to/game_scarlett_master.exe'"
    printf '%s\n' play "$(winpath "$GAME_EXE")"
}

cmd_check() {
    load_conf
    echo "VIctory on Linux: $VICTORY_HOME"
    echo "System"
    if command -v nvidia-smi >/dev/null; then
        local gpu drv vram
        IFS=, read -r gpu drv vram < <(nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader | head -n1)
        c_ok "GPU:$gpu, driver$drv, VRAM$vram"
        case "$gpu" in
            *"RTX 20"*|*"RTX 30"*) c_ok "RTX 20/30: DLSS-G needs DLSS Unlocked ('unlock'); otherwise GPU MFG is used" ;;
            *"RTX 40"*|*"RTX 50"*) c_ok "RTX 40/50: DLSS-G works natively" ;;
        esac
        [[ "${drv%%.*}" -ge 570 ]] 2>/dev/null || c_warn "driver older than 570: update nvidia / nvidia-open"
    else
        c_no "nvidia-smi (NVIDIA proprietary/open driver)"
    fi
    local ram; ram=$(awk '/MemTotal/ {printf "%d", $2/1048576}' /proc/meminfo)
    if (( ram >= 30 )); then c_ok "RAM ${ram} GB"; else c_warn "RAM ${ram} GB (upstream wants 32): keep zram on, close the browser"; fi
    if swapon --show=NAME --noheadings 2>/dev/null | grep -q zram; then c_ok "zram swap"; else c_warn "no zram swap (CachyOS: systemctl enable --now systemd-zram-setup@zram0)"; fi
    command -v vulkaninfo >/dev/null && vulkaninfo --summary 2>/dev/null | grep -q NVIDIA && c_ok "Vulkan on NVIDIA" || c_warn "vulkaninfo missing or no NVIDIA Vulkan device (pacman -S vulkan-tools)"
    local proton
    for proton in /usr/share/steam/compatibilitytools.d/proton-cachyos* "$HOME"/.steam/root/compatibilitytools.d/GE-Proton* "$HOME"/.local/share/Steam/compatibilitytools.d/*; do
        [[ -d "$proton" ]] && { c_ok "Proton: $proton"; break; }
    done
    [[ -d "$proton" ]] || c_no "proton-cachyos (sudo pacman -S proton-cachyos) or GE-Proton"
    command -v umu-run >/dev/null && c_ok "umu-run (for 'run' outside Steam)" || c_warn "umu-run not installed (only needed outside Steam: pacman -S umu-launcher)"
    echo "VIctory"
    [[ -f "$BIN/victory.exe" ]] && c_ok "$BIN/victory.exe" || c_no "victory.exe ('build' or 'install <victory.exe>')"
    if [[ -n "$GAME_EXE" && -f "$GAME_EXE" ]]; then c_ok "game: $GAME_EXE"; else c_no "game exe ('game /path/to/game_scarlett_master.exe')"; fi
    if unlocked_installed; then
        c_ok "DLSS Unlocked ($(cut -d' ' -f1 "$LOCK" 2>/dev/null || echo '?'))"
        local sl; sl="$(streamline_dir || true)"
        [[ -n "$sl" ]] && c_ok "Streamline: $sl" || c_warn "no sl.interposer.dll under $BIN/OptiScaler: DLSS will be off"
    else
        c_warn "DLSS Unlocked not installed ('unlock'): GPU MFG will do frame generation"
    fi
}

cmd_install() {
    local exe="${1:-}"
    [[ -f "$exe" ]] || die "usage: $0 install /path/to/victory.exe"
    mkdir -p "$BIN"
    install -m 0755 "$exe" "$BIN/victory.exe"
    echo "installed $BIN/victory.exe"
}

cmd_build() {
    command -v cargo >/dev/null || die "install Rust first: sudo pacman -S rustup && rustup default stable"
    command -v cargo-xwin >/dev/null || cargo install --locked cargo-xwin
    rustup target add x86_64-pc-windows-msvc >/dev/null
    # blake3's assembly wants MASM (ml64.exe): LLVM's llvm-ml does it.
    local tools; tools="$(mktemp -d)"; trap 'rm -rf "$tools"' RETURN
    if ! command -v ml64.exe >/dev/null; then
        local ml; ml="$(command -v llvm-ml || ls /usr/lib/llvm*/bin/llvm-ml 2>/dev/null | head -n1 || true)"
        [[ -n "$ml" ]] || die "llvm-ml not found: sudo pacman -S llvm clang lld"
        printf '#!/bin/sh\nexec "%s" -m64 "$@"\n' "$ml" > "$tools/ml64.exe"; chmod +x "$tools/ml64.exe"
    fi
    echo "cargo-xwin downloads Microsoft's CRT and Windows SDK headers/libs; by building you accept their license."
    (cd "$REPO_ROOT" && PATH="$tools:$PATH" XWIN_ACCEPT_LICENSE=1 \
        RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static" \
        cargo xwin build --release --locked -p victory --target x86_64-pc-windows-msvc)
    cmd_install "$REPO_ROOT/target/x86_64-pc-windows-msvc/release/victory.exe"
}

cmd_game() {
    local exe="${1:-}"
    [[ -f "$exe" ]] || die "usage: $0 game /path/to/game_scarlett_master.exe"
    [[ "$(basename "$exe")" == game_scarlett_master.exe ]] || c_warn "expected game_scarlett_master.exe, got $(basename "$exe")"
    mkdir -p "$VICTORY_HOME"
    printf 'GAME_EXE=%q\n' "$(realpath "$exe")" > "$CONF"
    echo "game: $(realpath "$exe")"
}

cmd_unlock() {
    local tag="${1:-}"
    command -v unzip >/dev/null || die "needs unzip"
    [[ -f "$BIN/victory.exe" ]] || die "install victory.exe first ('build' or 'install')"
    local work; work="$(mktemp -d)"; trap 'rm -rf "$work"' RETURN
    local rtag name
    if [[ -f "$tag" ]]; then
        # A dlss-unlocked-standalone-<tag>.zip downloaded by hand from the Releases page.
        name="$(basename "$tag")"; cp "$tag" "$work/$name"
        rtag="${name#dlss-unlocked-standalone-}"; rtag="${rtag%.zip}"
    else
        command -v curl >/dev/null && command -v python3 >/dev/null || die "needs curl and python3"
        local api="https://api.github.com/repos/$UNLOCKED_REPO/releases/${tag:+tags/}${tag:-latest}"
        local json; json="$(curl -fsSL "$api")" || die "could not reach $api (download the standalone zip from https://github.com/$UNLOCKED_REPO/releases and run: $0 unlock /path/to/zip)"
        local found; found="$(python3 -I -c '
import json, sys
r = json.load(sys.stdin)
for a in r.get("assets", []):
    n = a["name"]
    if n.startswith("dlss-unlocked-standalone") and n.endswith(".zip"):
        print(r["tag_name"], n, a["browser_download_url"]); break
' <<<"$json")"
        [[ -n "$found" ]] || die "no dlss-unlocked-standalone-*.zip in release ${tag:-latest}"
        local url; read -r rtag name url <<<"$found"
        echo "downloading $name ($rtag)"
        curl -fL --progress-bar -o "$work/$name" "$url"
    fi
    local sum; sum="$(sha256sum "$work/$name" | cut -d' ' -f1)"
    # Pinned: once a tag is installed, the same tag must have the same bytes.
    if [[ -f "$LOCK" ]] && read -r ltag lsum < "$LOCK" && [[ "$ltag" == "$rtag" && "$lsum" != "$sum" ]]; then
        die "SHA-256 of $rtag changed ($lsum -> $sum): refusing (delete $LOCK to accept)"
    fi
    echo "sha256 $sum"
    mkdir -p "$work/x"; unzip -q "$work/$name" -d "$work/x"
    # The archive's root: dxgi.dll (OptiScaler) beside OptiScaler.ini and OptiScaler/.
    local ini; ini="$(find "$work/x" -maxdepth 3 -name OptiScaler.ini -print -quit)"
    local root; root="$(dirname "${ini:-$work/x/none}")"
    [[ -f "$root/dxgi.dll" && -d "$root/OptiScaler" ]] || die "not a DLSS Unlocked standalone zip (no dxgi.dll + OptiScaler.ini + OptiScaler/)"
    # Upgrade: remove the previous version's files, keep a changed OptiScaler.ini.
    [[ -f "$BIN/OptiScaler.ini" ]] && cp "$BIN/OptiScaler.ini" "$work/ini.keep"
    rm -rf "$BIN/OptiScaler" "$BIN/dxgi.dll" "$BIN/OptiScaler.ini"
    # Only what VIctory needs: OptiScaler (dxgi.dll), its ini, its companion folder.
    # Not copied: the DLSS-NR forwarder (nvngx*_dlssnr.dll, not from NVIDIA), REPatch (RE Engine only).
    cp "$root/dxgi.dll" "$root/OptiScaler.ini" "$BIN/"
    cp -r "$root/OptiScaler" "$BIN/"
    if [[ -f "$work/ini.keep" && "${RESET_INI:-0}" != 1 ]]; then cp "$work/ini.keep" "$BIN/OptiScaler.ini"; fi
    [[ -d "$root/Licenses" ]] && cp -r "$root/Licenses" "$BIN/OptiScaler/Licenses"
    printf '%s %s\n' "$rtag" "$sum" > "$LOCK"
    echo "DLSS Unlocked $rtag installed into $BIN"
    [[ -n "$(streamline_dir || true)" ]] || c_warn "no sl.interposer.dll found in the release: DLSS needs Streamline (victory get-dlss on Windows)"
}

cmd_steam() {
    load_conf
    [[ -f "$BIN/victory.exe" ]] || die "install victory.exe first"
    local env; env="$(launch_env | sed -E 's/^([^=]+)=(.*)$/\1="\2"/' | tr '\n' ' ')"
    local args; mapfile -t args < <(play_args)
    cat <<EOF

Steam > Games > Add a Non-Steam Game > Browse > $BIN/victory.exe

Then right-click it > Properties:
  Shortcut name : VIctory
  Start in      : "$BIN"
  Launch options:
    $env%command% ${args[0]} "${args[1]}" ${DEFAULT_PLAY_ARGS[*]}

  Compatibility > Force the use of a specific Steam Play compatibility tool:
    proton-cachyos (or GE-Proton 10+)

In game: F1 settings (frame generation 2x/3x/4x, DLSS, Reflex), F3 stats,
Insert = OptiScaler overlay (DLSS-G / MFG unlocker status), F8 frees the mouse.
EOF
}

cmd_run() {
    load_conf
    command -v umu-run >/dev/null || die "umu-run not installed (sudo pacman -S umu-launcher) — or use Steam ('$0 steam')"
    [[ -f "$BIN/victory.exe" ]] || die "install victory.exe first"
    local args; mapfile -t args < <(play_args)
    mkdir -p "$PFX"
    local env; mapfile -t env < <(launch_env)
    local proton="${PROTONPATH:-}"
    if [[ -z "$proton" ]]; then
        for p in /usr/share/steam/compatibilitytools.d/proton-cachyos*; do [[ -d "$p" ]] && proton="$p"; done
    fi
    cd "$BIN"
    exec env "${env[@]}" WINEPREFIX="$PFX" GAMEID=umu-default ${proton:+PROTONPATH="$proton"} \
        umu-run "$BIN/victory.exe" "${args[@]}" "${@:-${DEFAULT_PLAY_ARGS[@]}}"
}

cmd_warm() {
    load_conf
    command -v umu-run >/dev/null || die "umu-run not installed (sudo pacman -S umu-launcher)"
    [[ -n "$GAME_EXE" ]] || die "no game set ('game /path/to/game_scarlett_master.exe')"
    local env; mapfile -t env < <(launch_env)
    local dir targets=() f; dir="$(dirname "$GAME_EXE")"
    for f in shaders.rpf XboxBvhBuilder.dll amd_fidelityfx_upscaler_xbox.dll game_scarlett_master.exe; do
        [[ -f "$dir/$f" ]] && targets+=("$(winpath "$dir/$f")")
    done
    local jobs; jobs="$(nproc)"
    cd "$BIN"
    # Same as PLAY_FRAMEGEN.cmd warm: translate the title's shaders, then the pipelines seen before.
    env "${env[@]}" WINEPREFIX="$PFX" GAMEID=umu-default umu-run "$BIN/victory.exe" shaders --jobs "$jobs" "${targets[@]}"
    env "${env[@]}" WINEPREFIX="$PFX" GAMEID=umu-default umu-run "$BIN/victory.exe" warm --used --jobs $(( jobs / 2 ))
}

case "${1:-check}" in
    check) cmd_check ;;
    build) cmd_build ;;
    install) shift; cmd_install "$@" ;;
    unlock) shift; cmd_unlock "$@" ;;
    game) shift; cmd_game "$@" ;;
    steam) cmd_steam ;;
    run) shift; cmd_run "$@" ;;
    warm) cmd_warm ;;
    -h|--help|help) sed -n '2,20p' "$0" ;;
    *) die "unknown command '$1' (try: check build install unlock game steam run warm)" ;;
esac
