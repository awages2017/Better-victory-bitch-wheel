@echo off
rem Interactive GTA VI launcher on VIctory-NVIDIA: pick Profile, DLSS level, and Frame Gen separately.
rem   PLAY_FRAMEGEN.cmd          interactive 3-step menu
rem   PLAY_FRAMEGEN.cmd check    show paths and readiness
rem   PLAY_FRAMEGEN.cmd warm     pre-warm DXIL shaders and NVIDIA pipelines only
setlocal
set "PS1=%~dp0scripts\play-gta6-framegen.ps1"
set "PSH=powershell"
where pwsh >nul 2>nul && set "PSH=pwsh"
if not exist "%PS1%" (
  echo Not found: %PS1%
  pause
  exit /b 1
)
if /i "%~1"=="check" (
  %PSH% -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Check
  pause
  exit /b 0
)
if /i "%~1"=="warm" (
  %PSH% -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -WarmOnly
  pause
  exit /b %errorlevel%
)

echo ============================================================
echo   GTA VI - VIctory-NVIDIA  ^(DLSS 4 + Frame Generation^)
echo   Controls: Mouse=Look/Aim/Shoot ^| F8=Release ^| F=Car ^| Space=Jump ^| Shift=Sprint
echo ============================================================
echo.
echo [Step 1/3] Choose Console Profile:
echo   1. Series X 1080p-to-1440p          ^(Recommended for 8 GB VRAM - sharp shaders^)
echo   2. Series X 1440p                   ^(Native 1440p - 12 GB+ VRAM^)
echo   3. Series X EXTREME 1440p           ^(Native 1440p + High priority^)
echo   4. Series S                         ^(Lightweight^)
echo   5. Series S EXTREME                 ^(Lightweight + High priority^)
echo   W. Pre-warm shaders and NVIDIA pipelines now
echo   Q. Quit
echo.
choice /c 12345WQ /n /m "Profile [1-5, W, Q]: "
if errorlevel 7 goto :end
if errorlevel 6 (
  echo.
  %PSH% -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -WarmOnly
  goto :end
)
if errorlevel 5 (set "PROFILE=series-s-extreme") else if errorlevel 4 (set "PROFILE=series-s") else if errorlevel 3 (set "PROFILE=series-x-extreme") else if errorlevel 2 (set "PROFILE=series-x-1440") else (set "PROFILE=series-x-1080")

echo.
echo [Step 2/3] Choose DLSS 4 Level ^(Preset K^):
echo   1. Quality                          ^(Sharpest upscaled^)
echo   2. Balanced                         ^(Recommended balance^)
echo   3. Performance                      ^(Highest FPS^)
echo   4. DLAA                             ^(Native resolution + DLSS AA^)
echo   5. Off                              ^(Title's own upscaler^)
echo.
choice /c 12345 /n /m "DLSS [1-5]: "
if errorlevel 5 (set "DLSS=off") else if errorlevel 4 (set "DLSS=dlaa") else if errorlevel 3 (set "DLSS=performance") else if errorlevel 2 (set "DLSS=balanced") else (set "DLSS=quality")

echo.
echo [Step 3/3] Choose Frame Generation ^(ALL multipliers work on RTX 40!^):
echo   0. Off
echo   2. 2x                               ^(NVIDIA DLSS Frame Gen on RTX 40/50^)
echo   3. 3x                               ^(TRUE 3x on RTX 40 via GPU Optical-Flow + DLSS 4^)
echo   4. 4x                               ^(TRUE 4x on RTX 40 via GPU Optical-Flow + DLSS 4^)
echo   6. 6x                               ^(TRUE 6x on RTX 40 via GPU Optical-Flow + DLSS 4^)
echo.
choice /c 02346 /n /m "Frame Gen [0/2/3/4/6]: "
if errorlevel 5 (set "FG=6") else if errorlevel 4 (set "FG=4") else if errorlevel 3 (set "FG=3") else if errorlevel 2 (set "FG=2") else (set "FG=0")

:run
echo.
%PSH% -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Profile %PROFILE% -Dlss %DLSS% -FrameGenX %FG%

:end
echo.
pause
