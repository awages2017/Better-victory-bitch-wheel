# Playing on CachyOS (Linux)

This repository comes with a ready-built `target/diag/victory.exe` (Windows build, run through Proton),
the frame-generation DLLs in `ffx/fg`, and `play-cachyos.sh`, a Linux version of `Start 507KAZ Edition.cmd`.
No game files are included: you need your own dump's `game_scarlett_master.exe`.

## Setup (once)

```bash
sudo pacman -S --needed umu-launcher      # runs Windows programs with Proton outside Steam
git clone https://github.com/awages2017/Better-victory-bitch-wheel.git project-507
cd project-507
chmod +x play-cachyos.sh
```

(Or download the ZIP from GitHub and unzip it; then `chmod +x play-cachyos.sh`.)

## Play

```bash
./play-cachyos.sh /path/to/game_scarlett_master.exe   # first time: remembers the path
./play-cachyos.sh                                     # after that
```

The first start translates the game's shaders before launching: that takes a while.
umu-launcher downloads the latest GE-Proton on its first run.

Options (any order): `rt` (ray tracing), `noframegen`, `window`, `fps`, `safe`, `nopad`, `more`,
`brighter`, `reshaders`. Logs go to `logs/`.

## If it runs very slowly

Stock Proton's `wineserver` is slow with this title (the README measured 3-4 fps vs ~20 fps). Build the
patched one once (needs GE-Proton11-14 installed, e.g. with ProtonUp-Qt, plus
`sudo pacman -S --needed git base-devel autoconf flex bison perl python bluez-libs`):

```bash
bash linux/wineserver/build.sh
```

`play-cachyos.sh` uses the resulting `GE-Proton11-14-viewtree` automatically.

## Build hash

`target/diag/victory.exe` was cross-compiled from this repository's source (`cargo xwin build --locked
--profile diag -p victory --target x86_64-pc-windows-msvc`), SHA-256
`75ddd17392e5e24d3207fd09721ec72a106976061e71950f3216baacb0d12b70`.
