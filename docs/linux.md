# Linux / CachyOS (Steam + Proton), RTX 30-series frame generation

VIctory is a Windows program (Win32 + D3D12). On Linux it runs through
**Proton**: vkd3d-proton turns D3D12 into Vulkan, and dxvk-nvapi gives it
DLSS and Reflex. Frame generation on RTX 20/30 comes from
[DLSS Unlocked](https://github.com/ShyVortex/dlss-unlocked) (OptiScaler +
`dlssg_sm86`), or from VIctory's own GPU optical-flow generator when that is
not installed.

You need your **own** dump of the title (Xbox Series v1.0.2.1,
`game_scarlett_master.exe`). Nothing here contains or downloads game files.

Reference machine for the defaults: **RTX 3060 12 GB, 24 GB DDR4,
i5-11400F (6 cores / 12 threads)**, CachyOS, Steam.

## 1. System (once)

```bash
sudo pacman -S --needed steam proton-cachyos vulkan-tools unzip curl python
# NVIDIA driver: CachyOS installs nvidia-open (fine on RTX 30) with chwd; needs >= 570.
nvidia-smi
# 24 GB RAM is under the 32 GB upstream asks for: keep zram swap on (CachyOS default).
swapon --show
```

Optional, only to start it without Steam: `sudo pacman -S umu-launcher`.
Optional, only to build it yourself: `sudo pacman -S rustup llvm clang lld && rustup default stable`.

## 2. Get victory.exe

Either **download** the `victory-exe` artifact from this repository's
*Actions → Linux (cross-build victory.exe)* run, unzip it, and:

```bash
scripts/linux/victory-linux.sh install ~/Downloads/victory.exe
```

or **build** it here (cross-compiles with cargo-xwin, takes a few minutes; it
downloads Microsoft's CRT/SDK libraries and you accept their license):

```bash
scripts/linux/victory-linux.sh build
```

## 3. Point it at your dump

```bash
scripts/linux/victory-linux.sh game /path/to/your/dump/game_scarlett_master.exe
```

## 4. Frame generation on the RTX 3060: DLSS Unlocked

```bash
scripts/linux/victory-linux.sh unlock          # latest release from GitHub
# or a zip you downloaded from its Releases page:
scripts/linux/victory-linux.sh unlock ~/Downloads/dlss-unlocked-standalone-<tag>.zip
```

This puts OptiScaler's `dxgi.dll`, `OptiScaler.ini` and `OptiScaler/`
(including NVIDIA Streamline and the `dlssg_sm86` RTX 20/30 unlocker) beside
`victory.exe` in `~/.local/share/victory-linux/bin`, **not** in your dump.
The zip's SHA-256 is recorded in `dlss-unlocked.lock`; the same tag with
different bytes is refused. The DLSS-NR forwarder and REPatch are not
installed (VIctory does not use them).

These are third-party, closed-source DLLs loaded into the process. Fine for
an offline single-player title; don't use them with anything online.

Without DLSS Unlocked, frame generation still works: VIctory's own **GPU MFG**
(optical flow, any GPU) takes over automatically. It looks worse than DLSS-G
on fast motion.

## 5. Steam

```bash
scripts/linux/victory-linux.sh steam
```

prints exactly what to enter. In short:

1. *Games → Add a Non-Steam Game → Browse* → `~/.local/share/victory-linux/bin/victory.exe`.
2. *Properties → Launch options*: the line the script printed, e.g.
   ```
   PROTON_ENABLE_NVAPI="1" WINEDLLOVERRIDES="dxgi=n,b" PROTON_NVIDIA_NVCUDA="1" VICTORY_STREAMLINE_DIR="Z:\home\you\.local\share\victory-linux\bin\OptiScaler\streamline" VICTORY_SL_VERIFY="0" %command% play "Z:\path\to\game_scarlett_master.exe" --res 1440 --dlss quality --framegen 2 --fps 1000
   ```
3. *Compatibility → Force a specific Steam Play tool* → **proton-cachyos**.

In game: **F1** settings (frame generation off/2x/3x/4x live, DLSS level,
Reflex), **F3** stats (the FPS line says `DLSS-G` or `GPU MFG`),
**Insert** OptiScaler overlay (check the MFG unlocker is active),
**F8** frees the mouse.

Without Steam: `scripts/linux/victory-linux.sh run` (umu-run + proton-cachyos).

## 6. Shader pre-warm (recommended, once)

Live shader/pipeline compiles are the biggest cause of freezes. With umu-launcher:

```bash
scripts/linux/victory-linux.sh warm
```

This writes the cache into its own prefix (`~/.local/share/victory-linux/pfx`).
Steam uses a different prefix (`steamapps/compatdata/<id>`), so if you play
through Steam, the first runs warm Steam's cache instead.

## Settings for the RTX 3060 12 GB / i5-11400F / 24 GB

| Setting | Value | Why |
|---|---|---|
| Profile | Series X 1440p (`--res 1440`) | 12 GB VRAM has room; try `--res 1080to1440` if CPU-bound |
| DLSS | Quality (`--dlss quality`) | Balanced if GPU-bound; Preset K is heavier on Ampere, `--set VICTORY_DLSS_PRESET=e` is lighter |
| Frame gen | 2x (`--framegen 2`) | 3x/4x only if the base FPS is ≥ 40 |
| Texture room | 80% with FG on (default) | DLSS-G takes ~1–1.5 GB |
| Reflex | Boost (default when DLSS/FG is on) | |

Honest expectation: this layer is **CPU-heavy**. Upstream measured
17–19 base FPS indoors and 6–10 in dense streets on an i7-13650HX (20
threads). A 6-core i5-11400F will be at or below that, so frame generation
makes motion smoother but cannot fix the input latency of a ~20 FPS base.

## Switches added by this fork

| Variable | Values | Default |
|---|---|---|
| `VICTORY_FG_BACKEND` | `auto`, `dlssg`, `mfg`, `off` | `auto`: DLSS-G if Streamline reports it (native or unlocked), else GPU MFG |
| `VICTORY_SL_VERIFY` | `0`, `1` | on under Windows, off under Wine (WinVerifyTrust can't check NVIDIA's chain there) |
| `VICTORY_WINE` | `0`, `1` | auto-detected (`wine_get_version`) |

## Troubleshooting

- **Log says `DLSS Frame Generation is not supported here`** → OptiScaler didn't load:
  check `WINEDLLOVERRIDES="dxgi=n,b"`, that `dxgi.dll` is beside `victory.exe`,
  and `PROTON_NVIDIA_NVCUDA=1`. The FPS line then shows `GPU MFG` (fallback).
- **`Streamline: ... did not load`** → `VICTORY_STREAMLINE_DIR` must be the
  `Z:\...` path the script printed, and the folder must hold `sl.interposer.dll`.
- **Crash at start in the loader** → update proton-cachyos (VIctory needs
  `VirtualAlloc2` placeholders / `MapViewOfFile3`, Wine 9+).
- **Crash once in game, CPU-side** → try `--set VICTORY_PORT_CONSTANTS=0`
  (vkd3d-proton may not support `OpenExistingHeapFromAddress1`).
- Logs: VIctory's in the prefix's `%LOCALAPPDATA%\victory`, OptiScaler's
  `OptiScaler.log` beside `victory.exe`; `PROTON_LOG=1` for Proton's.
