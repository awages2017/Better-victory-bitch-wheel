# One-click GTA VI on trustno1-coder/VIctory-NVIDIA (foxhound base): DLSS Super Resolution + DLSS frame generation.
# PLAY_FRAMEGEN.cmd runs this. What it does, in order:
#   1. finds the game folder (game_dir.txt in the repository folder, else a search of every drive)
#   2. backs up the saves (%LOCALAPPDATA%\victory\data\7952987A) and checks every file by SHA-256
#   3. gets NVIDIA's DLSS files once (scripts\get-nvidia-sdks.ps1, from github.com/NVIDIA-RTX/Streamline)
#   4. starts scripts\play-foxhound.ps1, which builds the layer the first time (a few minutes)
# Modes: 1 Series X 1440p + DLSS Quality + frame generation 2x (default)
#        2 same without frame generation
#        3 Series S + DLSS Quality + frame generation 2x (faster, softer)
#        4 Series X 1440p + DLSS Performance + frame generation 2x
param(
    [ValidateSet('series-x-1080', 'series-x-1440', 'series-x-extreme', 'series-s', 'series-s-extreme')][string]$Profile = 'series-x-1080',
    [ValidateSet('quality', 'balanced', 'performance', 'dlaa', 'off')][string]$Dlss = 'balanced',
    [ValidateSet(0, 2, 3, 4, 5, 6)][int]$FrameGenX = 2,
    [string]$GameDir = '',
    [switch]$Check,
    [switch]$NoBackup,
    [switch]$WarmOnly,
    [switch]$SkipWarm
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent

# A game folder holds the executable and its data (a lone copy of the exe does not count).
function Test-GameDir([string]$d) {
    if (-not $d -or -not (Test-Path (Join-Path $d 'game_scarlett_master.exe'))) { return $false }
    return (Test-Path (Join-Path $d 'shaders.rpf')) -or (Test-Path (Join-Path $d 'MicrosoftGame.config'))
}
function Find-GameDir {
    $txt = Join-Path $repo 'game_dir.txt'
    if (Test-Path $txt) {
        $d = (Get-Content $txt -Encoding UTF8 -TotalCount 1).Trim().Trim('"')
        if (Test-GameDir $d) { return $d }
    }
    foreach ($drive in (Get-PSDrive -PSProvider FileSystem | Where-Object { $null -ne $_.Free })) {
        $cands = @(Get-ChildItem $drive.Root -Directory -ErrorAction SilentlyContinue)
        $cands += @($cands | ForEach-Object { Get-ChildItem $_.FullName -Directory -ErrorAction SilentlyContinue })
        foreach ($c in $cands) { if (Test-GameDir $c.FullName) { return $c.FullName } }
    }
    return $null
}

if (-not $GameDir) { $GameDir = Find-GameDir }
if (-not (Test-GameDir $GameDir)) {
    Write-Host 'Game folder not found. Put its full path on the first line of game_dir.txt in this folder.'
    exit 1
}
$gameExe = Join-Path $GameDir 'game_scarlett_master.exe'

$extreme = $Profile -in @('series-x-extreme', 'series-s-extreme', 'series-x-1080')
$opts = @{ Dlss = $Dlss; Fps = 60 }
switch ($Profile) {
    'series-x-1080'    { $opts.Res = '1080to1440'; $profileLabel = 'Series X 1080p->1440p (High priority)' }
    'series-x-1440'    { $opts.Res = '1440';       $profileLabel = 'Series X 2560x1440' }
    'series-x-extreme' { $opts.Res = '1440';       $profileLabel = 'Series X EXTREME 2560x1440 (High priority)' }
    'series-s'         { $opts.SeriesS = $true;    $profileLabel = 'Series S' }
    'series-s-extreme' { $opts.SeriesS = $true;    $profileLabel = 'Series S EXTREME (High priority)' }
}
if ($FrameGenX -ge 2) {
    $opts.FrameGen = $true
    $opts.FrameGenX = $FrameGenX
    $fgLabel = if ($FrameGenX -ge 3 -or $Dlss -eq 'off') { "Multi-Frame Gen ${FrameGenX}x (GPU Optical-Flow)" } else { "DLSS Frame Gen ${FrameGenX}x" }
} else {
    $fgLabel = 'Frame Gen Off'
}
$what = "$profileLabel | DLSS 4: $Dlss | $fgLabel"
$sl = Join-Path $repo 'nvidia-sdk\Streamline\bin\x64'
$victory = Join-Path $repo 'target\release\victory.exe'
$hags = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -Name HwSchMode -ErrorAction SilentlyContinue).HwSchMode
$isWin11 = [Environment]::OSVersion.Version.Build -ge 22000
$hagsOff = ($hags -eq 1) -or ($null -eq $hags -and -not $isWin11)
$hagsText = if ($hags -eq 2) {
    'on'
} elseif ($null -eq $hags -and $isWin11) {
    'default (on in Windows 11)'
} else {
    'off: frame generation needs it (Settings > Display > Graphics)'
}

if ($Check) {
    Write-Host "repo:    $repo"
    Write-Host "game:    $gameExe"
    Write-Host "setup:   $what"
    Write-Host "DLSS:    $(if (Test-Path (Join-Path $sl 'sl.interposer.dll')) { 'present' } else { 'not yet (downloaded at first start)' })"
    Write-Host "built:   $(if (Test-Path $victory) { 'yes' } else { 'no (built at first start)' })"
    Write-Host "HAGS:    $hagsText"
    exit 0
}
if (Get-Process victory -ErrorAction SilentlyContinue) { Write-Host 'The game is already running. Close it first.'; exit 1 }

# 2. Saves backup, verified file by file.
if (-not $NoBackup) {
    $src = Join-Path $env:LOCALAPPDATA 'victory\data\7952987A'
    if (Test-Path $src) {
        $root = if (Test-Path 'D:\') { 'D:\victory-save-backups' } else { Join-Path $env:USERPROFILE 'victory-save-backups' }
        $dst = Join-Path $root ('7952987A-{0:yyyyMMdd-HHmmss}-before-nvidia' -f (Get-Date))
        New-Item -ItemType Directory -Force $root | Out-Null
        Copy-Item $src $dst -Recurse -Force
        $files = @(Get-ChildItem $src -Recurse -File)
        $bad = 0
        foreach ($f in $files) {
            $t = Join-Path $dst $f.FullName.Substring($src.Length)
            try {
                if (-not (Test-Path $t) -or (Get-FileHash $f.FullName).Hash -ne (Get-FileHash $t).Hash) { $bad++ }
            } catch { $bad++ }
        }
        if ($bad) { Write-Host "Save backup check failed ($bad of $($files.Count) files). Not starting."; exit 1 }
        Write-Host "Saves backed up and checked: $dst ($($files.Count) files)"
    }
}

# 3. NVIDIA's DLSS and frame generation files, once.
if (-not (Test-Path (Join-Path $sl 'sl.interposer.dll'))) {
    Write-Host 'Getting NVIDIA DLSS files (about 70 MB, once) ...'
    try { & (Join-Path $PSScriptRoot 'get-nvidia-sdks.ps1') }
    catch { Write-Host "Could not get them ($($_.Exception.Message)): the game runs without DLSS and frame generation." }
}
if ($hagsOff) { Write-Host 'Hardware-accelerated GPU scheduling is off: frame generation will not work until it is on.' }

# 4. Pre-warm shaders & known NVIDIA pipelines so gameplay doesn't hitch on first sight.
if ((Test-Path $victory) -and -not $SkipWarm) {
    $cacheRoot = Join-Path $env:LOCALAPPDATA 'victory\cache'
    $shaderDone = Join-Path $cacheRoot 'shaders\.prewarmed-v1'
    if ($WarmOnly -or -not (Test-Path $shaderDone)) {
        Write-Host 'Pre-warming DXIL shader cache (once, takes ~1-2 min) ...'
        $shaderTargets = @()
        foreach ($f in @('shaders.rpf', 'XboxBvhBuilder.dll', 'amd_fidelityfx_upscaler_xbox.dll', 'game_scarlett_master.exe')) {
            $fp = Join-Path $GameDir $f
            if (Test-Path $fp) { $shaderTargets += $fp }
        }
        $env:VICTORY_GAME_DIR = $GameDir
        & $victory shaders --jobs 12 @shaderTargets
        if ($LASTEXITCODE -eq 0) {
            New-Item -ItemType Directory -Force (Split-Path $shaderDone) | Out-Null
            Set-Content -Path $shaderDone -Value (Get-Date -Format 'o')
        }
    }
    $earlyBook = Join-Path $cacheRoot 'pipelines\early-pipelines.txt'
    if (Test-Path $earlyBook) {
        Write-Host 'Pre-warming used NVIDIA GPU pipelines (only new ones since last run) ...'
        & $victory warm --used --jobs 6
    }
    if ($WarmOnly) {
        Write-Host 'Pre-warm complete.'
        exit 0
    }
}

# 5. Start (play-foxhound.ps1 builds target\release\victory.exe the first time).
if (-not (Test-Path $victory)) { Write-Host 'First start: building the layer, a few minutes ...' }
Write-Host "Starting GTA VI: $what"
Write-Host 'Controls: Mouse=Look | WASD=Move | Shift=Sprint | Space=Jump | F=Enter Car | R=Reload | Tab=Weapons | Q=Cover | E=Interact | Ctrl=Crouch'
Write-Host 'In the game: F1 settings menu, F3 stats panel, Alt+Tab releases mouse. Keep this window open while playing.'
$env:VICTORY_GAME_DIR = $GameDir
$ErrorActionPreference = 'Continue'
# Balanced worker pools: avoid oversubscribing hybrid P/E laptop CPUs (16-23 threads) so the submitting thread stays fast.
$cpus = [Environment]::ProcessorCount
$more = @{ VICTORY_PLACED_ORDER = '1' }
if ($cpus -ge 24) { $more.VICTORY_THIN_THREADS = '12'; $more.VICTORY_UNDER_THREADS = '8'; $more.VICTORY_LAND_THREADS = '8' }
elseif ($cpus -ge 16) { $more.VICTORY_THIN_THREADS = '8'; $more.VICTORY_UNDER_THREADS = '6'; $more.VICTORY_LAND_THREADS = '4' }
# Extreme: extra landing/pipeline workers on 24+ thread desktops.
if ($extreme -and $cpus -ge 24) { $more.VICTORY_LAND_THREADS = '12'; $more.VICTORY_PIPELINE_WORKERS = '4' }
if ($env:GTA6_NO_TUNE -eq '1') { $more = @{}; Write-Host 'GTA6_NO_TUNE=1: foxhound defaults (no pool or placed-order tuning).' }
else { Write-Host ("Tuning for {0} logical CPUs: {1}" -f $cpus, (($more.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' ')) }
$opts.More = $more
# Respect the user's chosen FrameGenX (2..6); driver caps RTX 40 to 2x automatically.
$gpuName = (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'NVIDIA' } | Select-Object -First 1).Name
if ($opts.FrameGen) {
    if ($env:GTA6_FRAMEGEN_X -match '^[2-6]$') { $opts.FrameGenX = [int]$env:GTA6_FRAMEGEN_X }
    $fgx = if ($opts.FrameGenX) { $opts.FrameGenX } else { 2 }
    Write-Host ('GPU: {0}; requested frame generation {1}x' -f $gpuName, $fgx)
}
if ($extreme) {
    # Raise the game to High priority once it is up (the submitting thread is the limit).
    $null = Start-Job -ArgumentList $repo -ScriptBlock {
        param($r)
        $end = (Get-Date).AddMinutes(15)
        while ((Get-Date) -lt $end) {
            $p = Get-Process victory -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$r*" }
            if ($p) { $p | ForEach-Object { $_.PriorityClass = 'High' }; break }
            Start-Sleep -Seconds 2
        }
    }
    Write-Host 'Extreme: the game process goes to High priority once it starts.'
}
& (Join-Path $PSScriptRoot 'play-foxhound.ps1') -Exe $gameExe -Build release @opts
