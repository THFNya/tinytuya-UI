param(
    [switch]$Release,
    [switch]$Run,
    [switch]$SkipRuntime,
    [switch]$SkipPackage,
    [switch]$Package
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$appSrc = Join-Path $root "src\app"

# --- Locate a Rust toolchain -------------------------------------------------
# Priority: an already working cargo in PATH, then the portable toolchain used on
# the development machine (TINYTUYA_UI_TOOLCHAIN or G:\TgWs3proxy\Tools\toolchain).
function Test-Cargo {
    try { & cargo --version *> $null; return $LASTEXITCODE -eq 0 } catch { return $false }
}

if (-not (Test-Cargo)) {
    $candidates = @()
    if ($env:TINYTUYA_UI_TOOLCHAIN) { $candidates += $env:TINYTUYA_UI_TOOLCHAIN }
    $candidates += "G:\TgWs3proxy\Tools\toolchain"
    $found = $null
    foreach ($tc in $candidates) {
        if (Test-Path (Join-Path $tc "cargo\bin\cargo.exe")) { $found = $tc; break }
    }
    if (-not $found) {
        throw "Rust toolchain not found. Install Rust (https://rustup.rs) or set TINYTUYA_UI_TOOLCHAIN to a portable toolchain folder."
    }
    $env:RUSTUP_HOME = Join-Path $found "rustup"
    $env:CARGO_HOME = Join-Path $found "cargo"
    $mingw = Join-Path $found "mingw64\mingw64\bin"
    if (Test-Path $mingw) { $env:PATH = "$(Join-Path $found 'cargo\bin');$mingw;$env:PATH" }
    else { $env:PATH = "$(Join-Path $found 'cargo\bin');$env:PATH" }
}

$env:CARGO_TARGET_DIR = Join-Path $root "target"
$config = if ($Release) { "release" } else { "debug" }
$configTitle = if ($Release) { "Release" } else { "Debug" }

# --- Runtime bundle ----------------------------------------------------------
if (-not $SkipRuntime) {
    & (Join-Path $PSScriptRoot "prepare-runtime.ps1")
    if ($LASTEXITCODE -ne 0) { throw "prepare-runtime failed" }
}

# --- Cargo build -------------------------------------------------------------
$cargoArgs = @("build")
if ($Release) { $cargoArgs += "--release" }
Write-Host "cargo $($cargoArgs -join ' ')"
Push-Location $appSrc
try {
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

# --- Package release / mirror to app\ ---------------------------------------
if ($Release -or $Package) {
    & (Join-Path $PSScriptRoot "package-release.ps1") -Configuration $config -SkipBuild -SkipRuntime
    if ($LASTEXITCODE -ne 0) { throw "package-release failed" }
} elseif (-not $SkipPackage) {
    # Debug convenience build: put the exe into app\ next to components.zip.
    $appOut = Join-Path $root "app"
    New-Item -ItemType Directory -Force -Path $appOut | Out-Null
    Copy-Item (Join-Path $root "target\x86_64-pc-windows-gnu\$config\tinytuya_ui.exe") (Join-Path $appOut "TinyTuyaUI.exe") -Force
    if (Test-Path (Join-Path $root "tools\build\components.zip")) {
        Copy-Item (Join-Path $root "tools\build\components.zip") (Join-Path $appOut "components.zip") -Force
    }
    Write-Host "Debug build copied to $appOut\TinyTuyaUI.exe"
}

if ($Run) {
    $exe = Join-Path $root "app\TinyTuyaUI.exe"
    if (!(Test-Path $exe)) { throw "Run target not found: $exe" }
    Start-Process -FilePath $exe -WorkingDirectory (Join-Path $root "app")
}
