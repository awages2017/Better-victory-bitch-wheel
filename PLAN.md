# Plan: betterVIctory fork — RTX 30-series frame gen + CachyOS

Fork of [mazenelnahal11/betterVIctory-Nvidia](https://github.com/mazenelnahal11/betterVIctory-Nvidia)
(GPL-3.0). Goal: run **your own** Xbox Series v1.0.2.1 dump on **CachyOS** with
an **RTX 30-series** card and working frame generation.

> Same rule as upstream: this repo never contains game files, decrypted
> executables, or NVIDIA/AMD binaries. The dump path lives in a git-ignored
> `game_dir.txt`. The `xtask` asset-policy check stays in CI.

---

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

---

## 1. Repository setup

1. Import upstream history into this repo (keeps attribution, makes later rebases easy):
   `git remote add upstream https://github.com/mazenelnahal11/betterVIctory-Nvidia && git fetch upstream && git merge upstream/main`
2. Keep `LICENSE` (GPL-3.0) and the upstream credits in the README. Add a fork section at the top.
3. Branches: `main` (our fork), `upstream-sync` (tracking upstream). Rebase our patches onto upstream every so often.
4. Keep the asset policy: `.gitignore` covers `game_dir.txt`, `*.exe` dumps, `sl.*.dll`, `nvngx*.dll`, caches.

---

## 2. Frame generation on RTX 30 (the core change)

Three tiers, in order of effort. Ship tier A first. It makes FG work right away.

### A. Route every FG request to the built-in GPU MFG on non-DLSS-G GPUs (small, do first)
- **Detect support** at startup: we already call `slIsFeatureSupported(FEATURE_DLSS_G)`
  (`streamline.rs:412`). Add a fallback: if FG was asked for and DLSS-G is not
  supported, set the MFG multiplier from `VICTORY_FRAMEGEN_X` (2x included) and log
  `DLSS-G unavailable on this GPU → using GPU Optical-Flow MFG`.
- Make `mfg::env_multiplier()` also accept the fallback value (an `AtomicU32`
  override set by streamline init), so `host.rs` picks MFG with no other changes.
- Fix `apps/victory/src/play.rs:217` (double-click path) and both launchers so that
  "2x" on RTX 20/30 sets `VICTORY_MFG_X=2` instead of `VICTORY_FRAMEGEN=1`.
- Default to **2x on RTX 30**. 3x+ from block-matching flow looks bad at low base FPS. Allow it, but warn.
- Keep Reflex Boost + DLSS SR on. They run on RTX 30.
- F1 menu label: show "GPU MFG" rather than "DLSS FG" when on the fallback path.

### B. Better MFG quality using the game's motion vectors + depth (medium)
The layer already tags **motion vectors, depth, and jitter** for DLSS
(`streamline/plan.rs`: `mvec_scale`, `constants`). The MFG ignores them and
estimates flow from luma alone, which smears on fast camera moves and disocclusions.
- Feed the DLSS-tagged MV + depth resources into the `flow` pass as the primary
  vector field. Keep block matching only as a refinement and for UI/particles
  that have no MVs.
- Use depth to settle occlusion in `warp` (nearer surface wins) instead of the bidirectional heuristic alone.
- Keep the HUD lock. Add a HUD mask from the pre-UI vs. post-UI frame if the layer can capture both.

### C. AMD FidelityFX FSR 3.1 Frame Generation (larger, best quality on RTX 30)
- FSR 3.1 FG is **MIT-licensed**, vendor-agnostic, runs on RTX 30, and is decoupled:
  it can sit on top of **DLSS SR** for upscaling.
- Integrate the FidelityFX SDK D3D12 backend (`ffxFrameGeneration` + its frame-interpolation
  swapchain, or the manual "present callback" mode, since the presenter is ours in `host.rs`).
- Inputs we already have: MVs, depth, jitter, camera near/far/FOV (from `plan.rs`), HUD-less color if available.
- Fetch the SDK DLLs with a script, like `Get-NVIDIA-DLSS.cmd` does now. Don't commit them.
- New mode: `VICTORY_FG_BACKEND=auto|dlssg|fsr3|mfg`. `auto` = DLSS-G on 40/50 → FSR3 on everything else → MFG fallback.
- Pacing: FSR3 needs steady frame pacing. Keep the `≤2.5 ms` MFG pacing cap logic, and test with Reflex on.

### Zero-code fallback on Linux (document it, no build needed)
- **lsfg-vk** (Vulkan layer for Lossless Scaling's frame gen, needs the Steam app
  Lossless Scaling) works on vkd3d-proton output with any GPU. Document it as a
  "works today" option while A–C are built.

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
  GPU arch → recommends FG backend), `./play.sh warm`, `./play.sh dlss` (fetch Streamline DLLs with curl).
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
| 3060 12 GB / 3080 12 GB / 3080 Ti | Series X 1440p | Quality | 2x (3x optional) | 90% |
| 3090 / 3090 Ti (24 GB) | Series X EXTREME | Quality/DLAA | 2x–3x | 92% |

- DLSS 4 Preset K (transformer) runs on RTX 30 but costs more than on 40-series. Offer **Preset E (CNN)** as a faster option for 3050/3060.
- FG adds latency. Target a base FPS ≥ 40 before turning FG on. Show a warning in F3 when the base FPS is below 30.

---

## 5. Milestones

| # | Deliverable | Done when |
|---|---|---|
| M1 | Fork imported, README fork section, `docs/linux.md` draft | Builds on Windows CI as before |
| M2 | Cross-compile with `cargo-xwin` on Linux + Linux CI job | `victory.exe` built on CachyOS |
| M3 | Runs under proton-cachyos: boots to menu (DLSS SR + Reflex, FG off) | Log shows DLSS SR supported, no loader faults |
| M4 | **Tier A**: FG fallback to GPU MFG on RTX 30, launchers fixed | F3 shows FG FPS ≈ 2× base on a 30-series card |
| M5 | Precompiled DXIL shaders, Wine safe-defaults, `play.sh` complete | Same results with `VICTORY_RUNTIME_FXC` unset |
| M6 | **Tier B**: MV/depth-guided MFG | Visibly less smearing in driving/camera-pan captures |
| M7 | **Tier C**: FSR 3.1 FG backend, `VICTORY_FG_BACKEND=auto` | FSR3 FG on RTX 30 with DLSS SR, stable pacing |
| M8 | RTX 30 profiles + warm-up under Proton | Shader/pipeline warm runs under Proton; fewer hitches |

## 6. Testing
- Unit tests: FG backend selection (`play.rs`-style env tests), MFG multiplier fallback, path conversion.
- Manual matrix: {Windows, CachyOS/Proton} × {FG off, MFG 2x, FSR3 2x} × {8 GB, ≥10 GB card}.
  Record base FPS, FG FPS, frame-time 1% lows, VRAM (F3 + MangoHud on Linux).
- Watch the logs for: `Streamline: DLSS Frame Generation is not supported here` (expected on RTX 30),
  the MFG fallback line, `OpenExistingHeapFromAddress1` result, placeholder self-test result.

## 7. Open questions for you
1. Which exact 30-series card and how much RAM? Sets the default profile (section 4).
2. Steam (non-Steam game + proton-cachyos) or `umu-run`/Lutris/Heroic?
3. OK with an FSR 3.1 dependency (AMD SDK fetched at setup) for the best RTX 30 quality, or MFG-only?
4. Build `victory.exe` on CachyOS (cargo-xwin), or download it from GitHub Actions?
