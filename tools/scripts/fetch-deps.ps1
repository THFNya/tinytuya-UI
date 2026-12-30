# Re-downloads everything needed to build components.zip from source:
# embedded Python 3.12.10 (amd64) and cp312 wheels of tinytuya + dependencies.
param(
    [string]$PythonVersion = "3.12.10",
    [string]$TinyTuyaVersion = "1.22.0"
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$downloads = Join-Path $root "tools\downloads"
$wheels = Join-Path $downloads "wheels"
New-Item -ItemType Directory -Force -Path $wheels | Out-Null

$embedUrl = "https://www.python.org/ftp/python/$PythonVersion/python-$PythonVersion-embed-amd64.zip"
$embedZip = Join-Path $downloads "python-embed.zip"
if (Test-Path $embedZip) {
    Write-Host "Python embed already present: $embedZip"
    $answer = Read-Host "Re-download? [y/N]"
    if ($answer -match '^[Yy]') {
        Invoke-WebRequest -Uri $embedUrl -OutFile $embedZip -UseBasicParsing -TimeoutSec 120
    }
} else {
    Write-Host "Downloading $embedUrl"
    Invoke-WebRequest -Uri $embedUrl -OutFile $embedZip -UseBasicParsing -TimeoutSec 120
}

if (-not (Get-Command python -ErrorAction SilentlyContinue)) { throw "Python 3.10+ is required on the build machine to download wheels (python -m pip)" }
Write-Host "Downloading wheels for tinytuya==$TinyTuyaVersion (cp312, win_amd64)"
& python -m pip download --only-binary=:all: --platform win_amd64 --python-version 3.12 --implementation cp --abi cp312 --dest $wheels "tinytuya==$TinyTuyaVersion" requests colorama cryptography
if ($LASTEXITCODE -ne 0) { throw "pip download failed" }
Get-ChildItem $wheels | Select-Object Name, Length
Write-Host "Done. Now run tools\scripts\build.ps1 -Release"
