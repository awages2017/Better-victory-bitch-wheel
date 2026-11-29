#!/usr/bin/env bash
# Project-507 (507KAZ Edition) on CachyOS / Arch Linux.
#
# A Linux port of "Start 507KAZ Edition.cmd" + scripts/play.ps1: it sets the same
# VICTORY_* settings (Performance mode, frame generation on, Series S profile,
# 4070 preset) and runs the prebuilt target/diag/victory.exe under Proton with
# umu-launcher (or plain wine if umu is not installed).
#
# One-time setup:
#   sudo pacman -S --needed umu-launcher        # runs Windows programs with Proton outside Steam
#   chmod +x play-cachyos.sh
#
# First start (remembers the path in game-path-linux.txt):
#   ./play-cachyos.sh /path/to/your/dump/game_scarlett_master.exe
# After that:
#   ./play-cachyos.sh [options]
#
# Options:
#   rt          the game's own ray-traced lighting (about a third slower)
#   noframegen  frame generation off
#   window      a window instead of full screen
#   fps         show the small frame-rate tag
#   safe        without the newest, faster ways (try this first when something breaks)
#   nopad       PlayStation controllers off (leave them to Steam Input)
#   more        let the game keep 6 GB in RAM
#   brighter    bounce-light floor 1.0
#   reshaders   translate the game's shaders again before starting
#
# Environment overrides:
#   GAME_EXE=/path/to/game_scarlett_master.exe   instead of game-path-linux.txt
#   PROTONPATH=/path/to/a/Proton                 which Proton umu uses. Default: the patched
#       GE-Proton11-14-viewtree if linux/wineserver/build.sh made it, else the latest GE-Proton.
#   WINEPREFIX=/path                             default: ~/.local/share/project-507/prefix
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"   # victory.toml is looked for here
VICTORY="$HERE/target/diag/victory.exe"
[ -f "$VICTORY" ] || { echo "No $VICTORY. It should come with the repository (or build it: README.md)."; exit 1; }

# --- the game's executable --------------------------------------------------------------
if [ $# -gt 0 ] && [ -f "$1" ]; then
    GAME_EXE=$(realpath "$1"); shift
    printf '%s\n' "$GAME_EXE" > game-path-linux.txt
fi
if [ -z "${GAME_EXE:-}" ] && [ -f game-path-linux.txt ]; then
    GAME_EXE=$(head -n1 game-path-linux.txt | tr -d '\r')
fi
if [ -z "${GAME_EXE:-}" ] && command -v zenity >/dev/null; then
    GAME_EXE=$(zenity --file-selection --title="Project 507: pick your game_scarlett_master.exe" \
        --file-filter='game_scarlett_master.exe | game_scarlett_master.exe' --file-filter='*.exe' || true)
    [ -n "$GAME_EXE" ] && printf '%s\n' "$GAME_EXE" > game-path-linux.txt
fi
[ -n "${GAME_EXE:-}" ] && [ -f "$GAME_EXE" ] || {
    echo "Give the path of your own dump's game_scarlett_master.exe once:"
    echo "  ./play-cachyos.sh /path/to/game_scarlett_master.exe"
    exit 1
}

# --- options ----------------------------------------------------------------------------
RT=0 FG=1 WINDOWED=0 PANEL=0 SAFE=0 DS4=1 WSMB="" FLOOR=0 RESHADERS=0
for a in "$@"; do
    case "${a,,}" in
        rt) RT=1 ;;
        noframegen) FG=0 ;;
        window) WINDOWED=1 ;;
        fps) PANEL=1 ;;
        safe) SAFE=1 ;;
        nopad) DS4=0 ;;
        more) WSMB=6144 ;;
        brighter) FLOOR=1.0 ;;
        reshaders) RESHADERS=1 ;;
        *) echo "Unknown option '$a' (see the top of this script)"; exit 1 ;;
    esac
done

# --- a Linux path as the Windows program sees it (Wine's Z: drive is /) ------------------
winpath() { local p; p=$(realpath -m -- "$1"); p=${p//\//\\}; printf 'Z:%s' "$p"; }

# --- settings: scripts/play.ps1 with -Console series-s -Machine 4070 -NoPanel -FrameGen ---
unset $(compgen -e | grep '^VICTORY_' || true)
export VICTORY_TEXTURE_NO_WAIT=1 VICTORY_RELAY=2 VICTORY_WIDE_BACK=1 VICTORY_CARD_REHASH_RUNS=1
export VICTORY_JOIN_COPIES=1 VICTORY_INDIRECT_WINDOW=1 VICTORY_RELAY_COPY=1 VICTORY_CARD_STEPS=2
export VICTORY_TITLE_PRIORITIES=0 VICTORY_SHOW_AFTER=1 VICTORY_D3D12_DRED=light
export VICTORY_MAP_THREADS=1
if [ "$SAFE" = 1 ]; then
    export VICTORY_UNDER_WIDE=0 VICTORY_LAND_ECHO=0
else
    export VICTORY_CARD_BUFFERS_MIN_KB=64 VICTORY_CARD_BUFFERS_MB=1536 VICTORY_CARD_WINDOWS_MB=1024
    export VICTORY_THIN=1 VICTORY_JOIN_PARTS=8 VICTORY_UPLOAD_AHEAD=1 VICTORY_INDIRECT_BATCH=2
fi
[ "$RT" = 1 ] && export VICTORY_BVH_BUILDER=1
[ "$WINDOWED" = 0 ] && export VICTORY_FULLSCREEN=1
[ "$PANEL" = 1 ] && export VICTORY_PANEL=1

# --- settings: the -More list of "Start 507KAZ Edition.cmd" (its defaults) ----------------
TOTAL_MB=$(awk '/^MemTotal:/ { print int($2 / 1024) }' /proc/meminfo)
WS=$(( TOTAL_MB - 9000 )); [ "$WS" -lt 3072 ] && WS=3072
[ -n "$WSMB" ] && WS=$WSMB
BAR=3072
if [ "$FG" = 1 ]; then
    if [ -f "$HERE/ffx/fg/amd_fidelityfx_loader_dx12.dll" ]; then
        export VICTORY_FRAMEGEN=1 VICTORY_FFX_FG_DIR="$(winpath "$HERE/ffx/fg")"
        BAR=2048
    else
        echo "Frame generation is OFF: its DLLs are not in $HERE/ffx/fg."
    fi
fi
export VICTORY_LOG=info VICTORY_AMBIENT=0.8 VICTORY_AMBIENT_FLOOR=$FLOOR VICTORY_AMBIENT_SHADE=1.8,1.2
export VICTORY_ACTIVATE_RAYS=1 VICTORY_RT_RESOLVE=0 VICTORY_PASS_TIMES=0
export VICTORY_FRAME_INTERVAL_MS=0 VICTORY_TITLE_FPS=30 VICTORY_UI_PLANE=0 VICTORY_UI_VIEWBOX=1
export VICTORY_SKIP_PIPELINES=5dc3b25986622949,6f225b641c5b0708,02384a60fda6f2d0,731a39171b568298
export VICTORY_EARLY_DEPTH=1 VICTORY_TEXTURE_ROOM_PERCENT=95 VICTORY_CARD_RESERVE_BUDGETS=0
export VICTORY_AMBIENT_AIR=1.5 VICTORY_BAKE_TEXTURES_MS=20000 VICTORY_PIPELINE_WORKERS=8
export VICTORY_THIN_THREADS=12 VICTORY_UNDER_THREADS=8 VICTORY_LAND_THREADS=6
export VICTORY_DSTORAGE_IO=direct VICTORY_WORKING_SET_MB=$WS VICTORY_INPLACE=2
export VICTORY_WINDOW_KB=64 VICTORY_WINDOW_TAILS=1 VICTORY_LEVELS_ON_DEMAND=0 VICTORY_OUTPUT=1920x1080
export VICTORY_PANEL_SIZE=55 VICTORY_PANEL_COMPACT=1 VICTORY_LANE_CORE=0 VICTORY_AMBIENT_SPECULAR=1
export VICTORY_READBACK_POOL=1 VICTORY_READBACK_POOL_MB=64 VICTORY_WINDOWS_BAR_MB=$BAR
export VICTORY_SUBMIT_FRAMES=2 VICTORY_SUBMIT_DEPTH=128 VICTORY_WIDE_THREADS=10 VICTORY_WIDE_SPIN=100
export VICTORY_TITLE_FAST_CORES=0 VICTORY_WC_NO_BACK=1 VICTORY_WC_NO_BACK_MIN_KB=1024
export VICTORY_HELPER_PRIORITY=1 VICTORY_PORT_GUARD=1 VICTORY_PLACED_ORDER=0
export VICTORY_ALLOCATOR_TRIM=1 VICTORY_BUDGET_PACK=1 VICTORY_SLOT_EVICT=0
export VICTORY_KBM_GTA=1 VICTORY_DUALSHOCK4=$DS4

# --- Proton -----------------------------------------------------------------------------
export WINEPREFIX=${WINEPREFIX:-$HOME/.local/share/project-507/prefix}
mkdir -p "$WINEPREFIX" logs
if command -v umu-run >/dev/null; then
    if [ -z "${PROTONPATH:-}" ]; then
        for d in "$HOME/.steam/root/compatibilitytools.d" "$HOME/.local/share/Steam/compatibilitytools.d"; do
            [ -d "$d/GE-Proton11-14-viewtree" ] && { PROTONPATH="$d/GE-Proton11-14-viewtree"; break; }
        done
    fi
    export PROTONPATH=${PROTONPATH:-GE-Proton} GAMEID=${GAMEID:-umu-default}
    export PROTON_ENABLE_NVAPI=1
    RUN=(umu-run)
    echo "Proton: $PROTONPATH (umu-launcher), prefix: $WINEPREFIX"
elif command -v wine >/dev/null; then
    RUN=(wine)
    echo "umu-launcher not found, using plain wine (needs vkd3d-proton for Direct3D 12)."
    echo "Better: sudo pacman -S umu-launcher"
else
    echo "Install umu-launcher first: sudo pacman -S umu-launcher"; exit 1
fi

GAME_WIN=$(winpath "$GAME_EXE")
STAMP=$(date +%Y%m%d-%H%M%S)
LOG="$HERE/logs/run-$STAMP.log"

# --- the first start translates the game's shaders (play.ps1 does the same) ---------------
if [ "$RESHADERS" = 1 ] || [ ! -f "$WINEPREFIX/.project-507-shaders-done" ]; then
    echo "Translating the game's shaders before the first start: this takes a while."
    if "${RUN[@]}" "$VICTORY" shaders "$(winpath "$(dirname "$GAME_EXE")")" 2>&1 | tee "$HERE/logs/shaders-$STAMP.log"; then
        touch "$WINEPREFIX/.project-507-shaders-done"
    else
        echo "Shader translation ended with an error; starting anyway (log: logs/shaders-$STAMP.log)."
    fi
fi

echo "Starting 507KAZ Edition; log: $LOG"
set +e
"${RUN[@]}" "$VICTORY" run "$GAME_WIN" --console series-s --execute 2>&1 | tee "$LOG"
code=${PIPESTATUS[0]}
echo "Exited with code $code. Log: $LOG"
exit "$code"
