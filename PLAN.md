# Plan: betterVIctory fork — RTX 30-series frame gen + CachyOS

Fork of [mazenelnahal11/betterVIctory-Nvidia](https://github.com/mazenelnahal11/betterVIctory-Nvidia)
(GPL-3.0). Goal: run **your own** Xbox Series v1.0.2.1 dump on **CachyOS** with
an **RTX 30-series** card and working frame generation.

> Same rule as upstream: this repo never contains game files, decrypted
> executables, or NVIDIA/AMD binaries. The dump path lives in a git-ignored
> `game_dir.txt`. The `xtask` asset-policy check stays in CI.

---

## Status (target machine: RTX 3060 12 GB, 24 GB DDR4, i5-11400F, CachyOS, Steam)

| Item | State |
|---|---|
| Upstream history merged | done |
| `victory.exe` cross-built on Linux (cargo-xwin + llvm-ml for blake3's MASM) | **done, builds** |
| Linux CI job + `victory-exe` artifact (`.github/workflows/linux.yml`) | done (first run pending) |
| Wine detection (`victory_core::wine`), `VICTORY_SL_VERIFY` (off under Wine) | done |
| `VICTORY_FG_BACKEND=auto\|dlssg\|mfg\|off`, auto fallback DLSS-G → GPU MFG | done |
| Double-click / `victory play`: FG without DLSS goes to GPU MFG | done (+ tests) |
| FPS line says `DLSS-G` or `GPU MFG` | done |
| `scripts/linux/victory-linux.sh` (check/build/install/unlock/game/steam/run/warm) | done; `unlock` tested with a mock zip only (no GitHub API access from the build sandbox) |
| `docs/linux.md` | done |
| **Running it on real hardware under Proton** | **not done: needs your machine** (M3–M5 below) |
| Precompiled DXIL shaders, `OpenExistingHeapFromAddress1` probe, placeholder self-test | todo (do once M3 shows which are needed) |
| MV/depth-guided GPU MFG (tier B) | todo |

Plan changes since the first draft: no FSR3 integration of our own (DLSS Unlocked routes DLSS-G → FSR3
already); no OptiScaler.ini preset of our own (DLSS Unlocked's shipped ini already turns on the MFG unlocker).

## 0. What upstream actually is (findings)

| Fact | Where | Consequence for us |
|---|---|---|
| Rust workspace, Win32 + D3D12 only (`windows` crate, ~500 `cfg` sites), CI on `windows-latest` | `Cargo.toml`, `.github/workflows/ci.yml` | No native Linux port. We run **under Proton** (vkd3d-proton for D3D12, dxvk-nvapi for DLSS/Reflex). |
| DLSS Frame Generation goes through Streamline `sl.dlss_g.dll` | `crates/victory-gpu/src/streamline.rs` | **Cannot work on RTX 30**: NVIDIA gates DLSS-G to RTX 40/50 (Ada's OFA + driver). No code change fixes that. |
| Their own **GPU optical-flow MFG** is pure D3D12 compute (SM 5.1) and runs on any GPU | `crates/victory-gpu/src/mfg.rs`, env `VICTORY_MFG_X=2..6` | **This works on RTX 30** today. But the launcher maps **2x → DLSS-G**, which fails silently on a 30-series card (`host.rs:~9980` only uses MFG when Streamline FG is *not* live). |
| DLSS Super Resolution + Reflex are separate from DLSS-G | `streamline.rs:409-412` | Both **work on RTX 30**, under Proton too (`PROTON_ENABLE_NVAPI=1`). |
| Heavy use of `VirtualAlloc2` + `MEM_RESERVE_PLACEHOLDER` + `MapViewOfFile3` | `victory-loader`, `victory-gpu` | Needs a recent Wine/Proton (placeholder support landed in Wine 9.x). Main risk for Linux. |
| `OpenExistingHeapFromAddress1` maps the 174 MB constants heap (`VICTORY_PORT_CONSTANTS=1`) | `victory-gpu` | vkd3d-proton support is uncertain. Fallback: `VICTORY_PORT_CONSTANTS=0`, which is slower on the CPU but safe. |
| Runtime `D3DCompile` (FXC, `cs_5_1`) for MFG/compose/indirect shaders | `mfg.rs`, `compose.rs`, `indirect.rs`, `inplace.rs`, `host.rs` | Wine's `d3dcompiler_47` (vkd3d-shader) may miscompile or reject them. Fix: **precompile at build time** and embed the bytecode. |
| Windows launchers (`.cmd` / `.ps1`) | `PLAY_FRAMEGEN.cmd`, `scripts/*.ps1` | Need a bash launcher for Linux. |
| Streamline is loaded from `VICTORY_STREAMLINE_DIR` (default `%LOCALAPPDATA%\victory\...`) and `sl.interposer.dll` is **always** Authenticode-checked with `WinVerifyTrust` | `streamline.rs:336-341, 508` | Lets us point it at DLSS Unlocked's Streamline folder. `WinVerifyTrust` may fail under Wine, so we need an opt-out. |

---

## 1. Repository setup

1. Import upstream history into this repo (keeps attribution, makes later rebases easy):
   `git remote add upstream https://github.com/mazenelnahal11/betterVIctory-Nvidia && git fetch upstream && git merge upstream/main`
2. Keep `LICENSE` (GPL-3.0) and the upstream credits in the README. Add a fork section at the top.
3. Branches: `main` (our fork), `upstream-sync` (tracking upstream). Rebase our patches onto upstream every so often.
4. Keep the asset policy: `.gitignore` covers `game_dir.txt`, `*.exe` dumps, `sl.*.dll`, `nvngx*.dll`, caches.

---

## 2. Frame generation on RTX 30 (the core change)

### Key input: [ShyVortex/dlss-unlocked](https://github.com/ShyVortex/dlss-unlocked)
A package built on OptiScaler that **turns on DLSS Frame Generation / MFG on RTX 20/30**
for any D3D12 program that calls Streamline DLSS-G. It supports Proton. It bundles:
- **`dlssg_sm86`** (sdli1995 / SilyNoMeta): native DLSS-G/MFG unlocker for Turing/Ampere (2x–4x).
- **DLSSG→FSR3** (Nukem9): converts DLSS-G calls into AMD FSR 3.1 frame generation (fallback).
- OptiScaler as the `dxgi.dll` proxy that loads everything, an nvapi spoof, Streamline 2.14.16, and an in-game overlay (`Insert`).

**Why it fits VIctory:** its only requirement is "the program calls Streamline DLSS SR + DLSS-G".
**VIctory already does that** (`streamline.rs`: `slDLSSGSetOptions`, tagged MVs/depth/HUD-less,
PCL markers). From the unlocker's view, `victory.exe` is the game. So we don't need to write
our own FSR3 integration (the old tier C). DLSS Unlocked already routes DLSS-G to native-on-Ampere or FSR3.

### Tier A: DLSS Unlocked integration (do first, mostly launcher + small code changes)
1. **Setup script** `scripts/get-dlss-unlocked.sh` (and a `.ps1` for Windows):
   downloads a **pinned** `dlss-unlocked-standalone-*.zip` release, checks its **SHA-256**,
   and unpacks it into `~/.local/share/victory/dlss-unlocked/<version>/`.
   **Never commit those binaries to this repo** (same asset policy as upstream).
2. **Placement**: copy `dxgi.dll`, `OptiScaler.ini` and `OptiScaler/` next to `victory.exe`
   (OptiScaler hooks the process that loads it, and that process is `victory.exe`; nothing goes in the game dump folder).
   Skip the optional `nvngx_dlssnr` / REPatch files. VIctory doesn't need them, and the DLSS-NR
   DLL is pulled from a file-sharing host (catbox), not from NVIDIA.
3. **Point VIctory at the bundled Streamline**: `VICTORY_STREAMLINE_DIR=<victory dir>/OptiScaler/streamline`.
4. **Code: signature check opt-out.** Add `VICTORY_SL_VERIFY=0` to skip `WinVerifyTrust`, and default it to off
   **only when Wine is detected** (Wine's wintrust often can't build the chain). On Windows it stays on.
5. **Code: let the RTX 30 DLSS-G path through.** With the unlocker loaded, `slIsFeatureSupported(DLSS_G)`
   should succeed. Check in logs that it does. If Streamline still says no, add `VICTORY_FRAMEGEN_FORCE=1`
   to skip VIctory's own gate and let OptiScaler handle it.
6. **Code: MFG multiplier on Ampere.** `VICTORY_FRAMEGEN_X=3/4` now goes to DLSS-G (`numFramesToGenerate`)
   instead of the optical-flow MFG. Stop forcing 3x+ to the in-house MFG when the unlocker is present
   (`play-gta6-framegen.ps1:62`, `play.rs:217`).
7. ~~OptiScaler.ini preset~~: not needed. DLSS Unlocked's own ini already has the MFG unlocker on
   (`[DLSSG] MfgUnlock`, `MfgUnlocker` auto → dlssg_sm86 on RTX 30). `unlock` keeps a changed ini on upgrade.
8. **Proton launch env** (from DLSS Unlocked's README, needed for `dlssg_sm86`):
   `WINEDLLOVERRIDES="dxgi=n,b" PROTON_ENABLE_NVAPI=1 PROTON_NVIDIA_NVCUDA=1`.
9. **F1/F3 labels**: show "DLSS-G (unlocked)" vs "GPU MFG" so it's clear which backend is running.

**Risks to test early (M3/M4):**
- OptiScaler hooks swapchain creation. VIctory builds its own swapchain in `host.rs` (3 buffers when MFG is on,
  its own present hook, pacing). Check that this doesn't double-hook or fight with `present_hook`. If it does,
  turn off VIctory's own present pacing when OptiScaler is detected (`GetModuleHandle("OptiScaler")`/dxgi export check).
- Frame-gen VRAM cost on 8–10 GB cards (DLSS-G ~1–1.5 GB). Lower `VICTORY_TEXTURE_ROOM_PERCENT` when it's on.
- These are unaudited closed-source DLLs injected into the process. Fine for a single-player offline title. Pin the versions and hashes.

### Tier B: improve the built-in GPU MFG (fallback, medium)
Still worth doing for when the unlocker breaks after a driver/Proton update:
- **Auto fallback**: if FG was asked for and DLSS-G is still not available (no unlocker, or it failed),
  route the request to `mfg.rs` (`VICTORY_MFG_X`, 2x default) instead of quietly running with no FG
  (today `host.rs:~9980` only uses MFG when Streamline FG is not live, but the launcher never sets `VICTORY_MFG_X` for 2x).
- Feed the DLSS-tagged **motion vectors + depth** (`streamline/plan.rs`) into the `flow`/`warp` passes
  instead of luma-only block matching. Depth decides occlusion.

### Zero-code fallback
- **lsfg-vk** (Lossless Scaling frame gen as a Vulkan layer, needs the Steam app) works on vkd3d-proton output on any GPU.
- DLSS Unlocked also bundles **NVSmooth30** (driver Smooth Motion on RTX 30). It's another driver-level option to try if both above fail.

### FG backend selection (final)
`VICTORY_FG_BACKEND=auto|dlssg|mfg|off`
- `auto`: DLSS-G if Streamline reports it (native on 40/50, **unlocked on 20/30**), else built-in MFG.

---

## 3. CachyOS / Proton support

### 3.1 System requirements (document in `docs/linux.md`)
- CachyOS with `linux-cachyos` kernel, **NVIDIA driver ≥ 570** (`nvidia-open` works on 30-series), `lib32-nvidia-utils`.
- Steam + **proton-cachyos** (from CachyOS repos) or GE-Proton 10+, or `umu-launcher` for running outside Steam.
- Env vars: `PROTON_ENABLE_NVAPI=1`, `DXVK_NVAPI_DRIVER_VERSION` only if needed,
  `VKD3D_CONFIG=dxr` only if ray tracing is tried, `PROTON_ENABLE_NGX_UPDATER=1` optional.
- Reflex on Linux: dxvk-nvapi + vkd3d-proton `VK_NV_low_latency2` (recent proton-cachyos / GE). Verify in logs.
- RAM: upstream wants 32 GB. With 16 GB, set up zram (CachyOS default) and use the 8 GB-VRAM profile.

### 3.2 Linux launcher `play.sh` (replaces `PLAY_FRAMEGEN.cmd` on Linux)
- Reads `game_dir.txt`, sets the `VICTORY_*` env vars (same menu: profile → DLSS level → FG multiplier),
  runs `victory.exe` through `umu-run` (or `proton run` with `STEAM_COMPAT_DATA_PATH`).
- Commands: `./play.sh`, `./play.sh check` (driver, Proton, nvapi, Vulkan extensions,
  GPU arch, DLSS Unlocked present + hash OK → recommends FG backend), `./play.sh warm`,
  `./play.sh dlss` (fetch Streamline DLLs), `./play.sh unlock` (fetch + install DLSS Unlocked, section 2).
- Sets `WINEDLLOVERRIDES="dxgi=n,b" PROTON_ENABLE_NVAPI=1 PROTON_NVIDIA_NVCUDA=1` when the unlocker is installed.
- Uses its own Wine prefix (`~/.local/share/victory/pfx`). Caches/saves go in the prefix's `%LOCALAPPDATA%\victory`.
- Optional: a `.desktop` file and a "Add as non-Steam game" how-to with launch options.

### 3.3 Code changes for Wine/vkd3d-proton compatibility
1. **Precompile HLSL**: move every `D3DCompile` source (`mfg`, `compose`, `indirect`,
   `inplace`, `host`) to `.hlsl` files. Compile them in `build.rs` with **DXC** to DXIL (SM 6.0, runs on Linux and Windows),
   embed with `include_bytes!`. Keep a runtime `D3DCompile` fallback behind `VICTORY_RUNTIME_FXC=1`.
2. **Wine detection** (`wine_get_version` export in `ntdll`): when present, log the Wine/Proton
   version and switch to safe defaults:
   - `VICTORY_PORT_CONSTANTS` → probe `OpenExistingHeapFromAddress1`; fall back to `0` on `E_NOTIMPL`/failure, not a crash.
   - Check `VirtualAlloc2` placeholder support at startup with a small reserve/split/map
     self-test. Fail early with a clear message ("update Proton to ≥ X").
   - Worker pool sizes (`THIN/UNDER/LAND`) based on `std::thread::available_parallelism`, not hybrid-Intel defaults.
3. **Exception handling**: the loader uses VEH + `SetUnhandledExceptionFilter` for title-code
   faults. Wine supports it, but test the write-site / guard-page paths (`write_sites.rs`) under Proton. Expect bugs here.
4. **HAGS / Windows-11 checks** in scripts: skip on Wine.
5. **Path handling**: accept `Z:\home\...` and plain Linux paths in `game_dir.txt` (convert with `winepath` semantics).

### 3.4 Building on CachyOS
- Option 1 (recommended): **cross-compile** on Linux with `cargo-xwin`:
  `rustup target add x86_64-pc-windows-msvc && cargo install cargo-xwin && cargo xwin build --release --target x86_64-pc-windows-msvc -p victory`.
  Check that `windows`-crate import libs and any MSVC-only build steps work. Fix any that don't.
- Option 2: GitHub Actions `windows-latest` builds `victory.exe` as a release artifact. You download it and run `play.sh`.
- Add a Linux CI job: `cargo xwin check` + `cargo test` for the platform-independent crates
  (`victory-pe`, `victory-formats`, `victory-pipeline`, `victory-shader`) + the asset-policy check.

---

## 4. RTX 30-series tuning profiles

VRAM varies a lot across the line, so ship per-card defaults (`play.sh check` picks one by VRAM):

| Card (VRAM) | Profile | DLSS SR | FG default | Texture room |
|---|---|---|---|---|
| 3050 / 3060 Ti / 3070 / 3070 Ti (8 GB) | Series S or X 1080p→1440p | Balanced/Performance | 2x | 85% |
| 3080 10 GB | Series X 1440p | Quality/Balanced | 2x | 88% |
| 3060 12 GB / 3080 12 GB / 3080 Ti | Series X 1440p | Quality | 2x (3x optional) | 88% |
| 3090 / 3090 Ti (24 GB) | Series X EXTREME | Quality/DLAA | 2x–3x | 92% |

- DLSS 4 Preset K (transformer) runs on RTX 30 but costs more than on 40-series. Offer **Preset E (CNN)** as a faster option for 3050/3060.
- DLSS-G (unlocked) costs ~1–1.5 GB VRAM. The texture room values above assume it's on.
- FG adds latency. Target a base FPS ≥ 40 before turning FG on. Show a warning in F3 when the base FPS is below 30.

---

## 5. Milestones

| # | Deliverable | Done when |
|---|---|---|
| M1 | Fork imported, README fork section, `docs/linux.md` draft | Builds on Windows CI as before |
| M2 | Cross-compile with `cargo-xwin` on Linux + Linux CI job | `victory.exe` built on CachyOS |
| M3 | Runs under proton-cachyos: boots to menu (DLSS SR + Reflex, FG off), `VICTORY_SL_VERIFY` opt-out | Log shows DLSS SR supported, no loader faults |
| M4 | **Tier A**: DLSS Unlocked fetched/pinned, `play.sh unlock`, OptiScaler preset, launch env | Log shows `DLSS Frame Generation is supported`, F3 FG FPS ≈ 2× base on RTX 30 |
| M5 | Ampere MFG 3x/4x through DLSS-G; `VICTORY_FG_BACKEND=auto` | 3x/4x stable, no swapchain/present-hook conflicts |
| M6 | Precompiled DXIL shaders, Wine safe defaults, `play.sh` complete | Same results with `VICTORY_RUNTIME_FXC` unset |
| M7 | **Tier B**: auto MFG fallback + MV/depth-guided MFG | FG still works with the unlocker removed |
| M8 | RTX 30 profiles + warm-up under Proton | Shader/pipeline warm runs under Proton; fewer hitches |

## 6. Testing
- Unit tests: FG backend selection (`play.rs`-style env tests), MFG multiplier fallback, path conversion.
- Manual matrix: {Windows, CachyOS/Proton} × {FG off, MFG 2x, FSR3 2x} × {8 GB, ≥10 GB card}.
  Record base FPS, FG FPS, frame-time 1% lows, VRAM (F3 + MangoHud on Linux).
  FG matrix: {DLSS-G via dlssg_sm86, DLSS-G→FSR3, built-in MFG} × {2x, 3x, 4x}.
- Watch the logs for: `Streamline: DLSS Frame Generation is supported` (with unlocker) / `not supported` (without),
  OptiScaler's own `OptiScaler.log`,
  the MFG fallback line, `OpenExistingHeapFromAddress1` result, placeholder self-test result.

## 7. Answers
1. RTX 3060 12 GB, 24 GB DDR4, i5-11400F → Series X 1440p, DLSS Quality, FG 2x, zram on.
2. Steam (non-Steam game + proton-cachyos); `run` via umu-run also available.
3. DLSS Unlocked: yes (pinned by SHA-256, DLSS-NR forwarder and REPatch skipped).
4. Both: `victory-linux.sh build`, or the Actions artifact.
