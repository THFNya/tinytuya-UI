param(
    [string]$OutputZip = ""
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not $OutputZip) { $OutputZip = Join-Path $root "tools\build\components.zip" }
$downloads = Join-Path $root "tools\downloads"
$build = Join-Path $root "tools\build"
$stage = Join-Path $build "runtime-stage"
$wheels = Join-Path $downloads "wheels"
$pythonZip = Join-Path $downloads "python-embed.zip"

if (!(Test-Path $pythonZip)) { throw "Missing $pythonZip" }
if (!(Test-Path $wheels)) { throw "Missing wheels directory $wheels" }

Add-Type -AssemblyName System.IO.Compression.FileSystem

Write-Host "Preparing embedded Python runtime stage..."
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
[System.IO.Compression.ZipFile]::ExtractToDirectory($pythonZip, $stage)

$site = Join-Path $stage "Lib\site-packages"
New-Item -ItemType Directory -Force -Path $site | Out-Null

foreach ($wheel in Get-ChildItem (Join-Path $wheels "*.whl")) {
    $zip = [System.IO.Compression.ZipFile]::OpenRead($wheel.FullName)
    try {
        foreach ($entry in $zip.Entries) {
            if ($entry.FullName.EndsWith("/")) { continue }
            $dest = Join-Path $site ($entry.FullName -replace '/', '\')
            New-Item -ItemType Directory -Force -Path (Split-Path $dest) | Out-Null
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
        }
    } finally {
        $zip.Dispose()
    }
}

# Remove bytecode caches that may come from wheels.
Get-ChildItem $site -Recurse -Directory -Filter "__pycache__" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force

# Bridge package (our own Python code).
$bridgeDst = Join-Path $stage "bridge\tinytuya_ui_bridge"
New-Item -ItemType Directory -Force -Path $bridgeDst | Out-Null
Copy-Item (Join-Path $root "src\bridge\tinytuya_ui_bridge\*.py") $bridgeDst -Force

# Configure the embedded interpreter path file.
$pth = Get-ChildItem $stage -Filter "python*._pth" | Select-Object -First 1
if (-not $pth) { throw "python*._pth not found in embedded Python archive" }
$pthContent = @(
    (Split-Path $pth.Name -Leaf).Replace("._pth", ".zip"),
    ".",
    "Lib\site-packages",
    "bridge",
    "import site"
)
Set-Content -Path $pth.FullName -Value $pthContent -Encoding ASCII

# Sanity check the embedded runtime and bridge.
$python = Join-Path $stage "python.exe"
$env:PYTHONPATH = ""
$check = & $python -X utf8 -B -c "import tinytuya, requests, cryptography, colorama, tinytuya_ui_bridge; print('runtime ok: tinytuya', tinytuya.__version__, 'python', __import__('platform').python_version())" 2>&1
if ($LASTEXITCODE -ne 0) { throw "Embedded runtime sanity check failed: $check" }
Write-Host $check

New-Item -ItemType Directory -Force -Path (Split-Path $OutputZip) | Out-Null
if (Test-Path $OutputZip) { Remove-Item -Force $OutputZip }
# Build the zip manually so entry names use forward slashes (standard, portable).
$srcFull = (Resolve-Path $stage).Path.TrimEnd('\')
$zip = [System.IO.Compression.ZipFile]::Open($OutputZip, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($file in Get-ChildItem $stage -Recurse -File) {
        $rel = $file.FullName.Substring($srcFull.Length + 1) -replace '\\', '/'
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.FullName, $rel, [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
    }
} finally {
    $zip.Dispose()
}
$size = [Math]::Round((Get-Item $OutputZip).Length / 1MB, 2)
$files = (Get-ChildItem $stage -Recurse -File | Measure-Object).Count
Write-Host "components.zip ready: $OutputZip ($size MB, $files files)"
