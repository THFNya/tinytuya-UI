param(
    [switch]$SkipRust,
    [switch]$SkipPython
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$failed = $false

if (-not $SkipRust) {
    Write-Host "=== Cargo tests ==="
    $tc = $env:TINYTUYA_UI_TOOLCHAIN
    if (-not $tc) { $tc = "G:\TgWs3proxy\Tools\toolchain" }
    try { & cargo --version *> $null } catch {
        if (Test-Path (Join-Path $tc "cargo\bin\cargo.exe")) {
            $env:RUSTUP_HOME = Join-Path $tc "rustup"
            $env:CARGO_HOME = Join-Path $tc "cargo"
            $mingw = Join-Path $tc "mingw64\mingw64\bin"
            if (Test-Path $mingw) { $env:PATH = "$(Join-Path $tc 'cargo\bin');$mingw;$env:PATH" }
        }
    }
    $env:CARGO_TARGET_DIR = Join-Path $root "target"
    Push-Location (Join-Path $root "src\app")
    try {
        & cargo test
        if ($LASTEXITCODE -ne 0) { $failed = $true }
    } finally { Pop-Location }
}

if (-not $SkipPython) {
    Write-Host "=== Python bridge tests (embedded runtime) ==="
    $py = Join-Path $root "tools\build\runtime-stage\python.exe"
    if (!(Test-Path $py)) {
        & (Join-Path $PSScriptRoot "prepare-runtime.ps1")
        if ($LASTEXITCODE -ne 0) { throw "prepare-runtime failed" }
    }
    $bridge = Join-Path $root "src\bridge"
    $tests = Join-Path $root "tests"
    $env:TINYTUYA_UI_TEST_BRIDGE = $bridge
    $env:TINYTUYA_UI_TEST_DIR = $tests
    $code = @"
import os, sys, unittest
sys.path.insert(0, os.environ['TINYTUYA_UI_TEST_BRIDGE'])
sys.path.insert(0, os.environ['TINYTUYA_UI_TEST_DIR'])
suite = unittest.TestLoader().discover(os.environ['TINYTUYA_UI_TEST_DIR'], pattern='test_*.py')
res = unittest.TextTestRunner(verbosity=2).run(suite)
sys.exit(0 if res.wasSuccessful() else 1)
"@
    & $py -X utf8 -B -c $code
    if ($LASTEXITCODE -ne 0) { $failed = $true }
}

if ($failed) { throw "Some tests failed" }
Write-Host "All tests passed."
