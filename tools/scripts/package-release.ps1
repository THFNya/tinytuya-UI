param(
    [string]$Configuration = "release",
    [switch]$SkipBuild,
    [switch]$SkipRuntime,
    [switch]$SkipSourceZip
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$appSrc = Join-Path $root "src\app"
$tools = Join-Path $root "tools"
$build = Join-Path $tools "build"
$downloads = Join-Path $tools "downloads"
$releaseRoot = Join-Path $root "release"
$dist = Join-Path $root "dist"
$appOut = Join-Path $root "app"

$cargoToml = Get-Content (Join-Path $appSrc "Cargo.toml") -Raw
if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "Cannot read version from Cargo.toml" }
$version = $Matches[1]
$archiveName = "TinyTuyaUI-$version-win64"
$stage = Join-Path $releaseRoot $archiveName

Write-Host "Packaging TinyTuya UI $version ($Configuration)"

# ---- 1. Runtime bundle -----------------------------------------------------
$componentsZip = Join-Path $build "components.zip"
if (-not $SkipRuntime) {
    & (Join-Path $PSScriptRoot "prepare-runtime.ps1") -OutputZip $componentsZip
    if ($LASTEXITCODE -ne 0) { throw "prepare-runtime failed" }
}
if (!(Test-Path $componentsZip)) { throw "Missing $componentsZip; run prepare-runtime.ps1 first" }

# ---- 2. Executable ---------------------------------------------------------
if (-not $SkipBuild) {
    $exePath = Join-Path $root "target\x86_64-pc-windows-gnu\$Configuration\tinytuya_ui.exe"
    if (!(Test-Path $exePath)) { throw "Executable not found: $exePath. Run cargo build first." }
}
$exePath = Join-Path $root "target\x86_64-pc-windows-gnu\$Configuration\tinytuya_ui.exe"
if (!(Test-Path $exePath)) { throw "Executable not found: $exePath" }

# ---- 3. Stage release folder ----------------------------------------------
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "docs") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "licenses") | Out-Null

Copy-Item $exePath (Join-Path $stage "TinyTuyaUI.exe") -Force
Copy-Item $componentsZip (Join-Path $stage "components.zip") -Force
Set-Content -Path (Join-Path $stage "VERSION") -Value $version -Encoding ASCII

foreach ($f in @("README.md", "CHANGELOG.md", "LICENSE")) {
    $src = Join-Path $root $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $stage $f) -Force }
}
# Docs (skip screenshots that are not referenced? copy everything under docs except internal drafts)
$docsSrc = Join-Path $root "docs"
if (Test-Path $docsSrc) {
    Copy-Item (Join-Path $docsSrc "*") (Join-Path $stage "docs") -Recurse -Force
}

# ---- 4. Licenses -----------------------------------------------------------
Copy-Item (Join-Path $root "LICENSE") (Join-Path $stage "licenses\TinyTuyaUI-LICENSE.txt") -Force
foreach ($lic in Get-ChildItem (Join-Path $appSrc "assets\licenses") -File -ErrorAction SilentlyContinue) {
    Copy-Item $lic.FullName (Join-Path $stage ("licenses\" + $lic.Name)) -Force
}
$runtimeStage = Join-Path $build "runtime-stage"
if (Test-Path (Join-Path $runtimeStage "LICENSE.txt")) {
    Copy-Item (Join-Path $runtimeStage "LICENSE.txt") (Join-Path $stage "licenses\Python-LICENSE.txt") -Force
}
$site = Join-Path $runtimeStage "Lib\site-packages"
if (Test-Path $site) {
    foreach ($distInfo in Get-ChildItem $site -Directory -Filter "*.dist-info") {
        $pkg = ($distInfo.Name -replace '-[0-9].*$', '')
        $licFiles = Get-ChildItem $distInfo.FullName -Recurse -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(LICENSE|COPYING|NOTICE)' }
        if ($licFiles) {
            foreach ($lf in $licFiles) {
                $target = Join-Path $stage ("licenses\" + $pkg + "-" + $lf.Name)
                Copy-Item $lf.FullName $target -Force
            }
        } else {
            Write-Host "  (no license file found in dist-info for $pkg; see METADATA)"
        }
        $meta = Join-Path $distInfo.FullName "METADATA"
        if (Test-Path $meta) {
            $target = Join-Path $stage ("licenses\" + $pkg + "-METADATA.txt")
            Copy-Item $meta $target -Force
        }
    }
}
$licReadme = @"
Third-party components bundled with TinyTuya UI
================================================

TinyTuya UI itself is distributed under the MIT License (TinyTuyaUI-LICENSE.txt).

Embedded Python runtime
  Python 3.12.10 (PSF License) - Python-LICENSE.txt
  https://www.python.org/

Python packages installed into the embedded runtime (licenses and METADATA are in this folder):
  tinytuya       MIT            https://github.com/jasonacox/tinytuya
  requests       Apache-2.0     https://github.com/psf/requests
  urllib3        MIT            https://github.com/urllib3/urllib3
  certifi        MPL-2.0        https://github.com/certifi/python-certifi
  charset-normalizer MIT       https://github.com/jawah/charset_normalizer
  idna           BSD-3-Clause   https://github.com/kjd/idna
  colorama       BSD-3-Clause   https://github.com/tartley/colorama
  cryptography   Apache-2.0 OR BSD-3-Clause  https://github.com/pyca/cryptography
  cffi           MIT            https://github.com/python-cffi/cffi
  pycparser      BSD-3-Clause   https://github.com/eliben/pycparser

Bundled fonts (OFL 1.1)
  Inter            Inter-OFL.txt        https://github.com/rsms/inter
  JetBrains Mono   JetBrainsMono-OFL.txt https://github.com/JetBrains/JetBrainsMono

Rust crates used to build TinyTuya UI (eframe/egui, serde, ureq, zip, sha2, chrono, windows-sys and their
transitive dependencies) are licensed under MIT / Apache-2.0 / Unicode-3.0 / Zlib terms; see Cargo.lock in
the source archive for the exact versions.
"@
Set-Content -Path (Join-Path $stage "licenses\THIRD_PARTY_NOTICES.txt") -Value $licReadme -Encoding UTF8

# ---- 5. Archives -----------------------------------------------------------
function New-CleanZip([string]$SourceDir, [string]$ZipPath) {
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    $srcFull = (Resolve-Path $SourceDir).Path.TrimEnd('\')
    $zip = [System.IO.Compression.ZipFile]::Open($ZipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in Get-ChildItem $SourceDir -Recurse -File) {
            $rel = $file.FullName.Substring($srcFull.Length + 1) -replace '\\', '/'
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.FullName, $rel, [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    } finally {
        $zip.Dispose()
    }
}

New-Item -ItemType Directory -Force -Path $dist | Out-Null
$zipPath = Join-Path $dist "$archiveName.zip"
New-CleanZip $stage $zipPath

if (-not $SkipSourceZip) {
    $srcStage = Join-Path $releaseRoot "TinyTuyaUI-$version-source"
    if (Test-Path $srcStage) { Remove-Item -Recurse -Force $srcStage }
    New-Item -ItemType Directory -Force -Path $srcStage | Out-Null
    foreach ($item in @("README.md", "CHANGELOG.md", "LICENSE", ".gitignore")) {
        $p = Join-Path $root $item
        if (Test-Path $p) { Copy-Item $p (Join-Path $srcStage $item) -Force }
    }
    foreach ($dir in @("docs", "src", "tests")) {
        $p = Join-Path $root $dir
        if (Test-Path $p) {
            Copy-Item $p (Join-Path $srcStage $dir) -Recurse -Force
            Get-ChildItem (Join-Path $srcStage $dir) -Recurse -Directory -Filter "__pycache__" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
            Get-ChildItem (Join-Path $srcStage $dir) -Recurse -File -Include "*.pyc" -ErrorAction SilentlyContinue | Remove-Item -Force
            # Do not ship the generated demo cache as a build artifact with absolute paths; resources are source.
        }
    }
    New-Item -ItemType Directory -Force -Path (Join-Path $srcStage "tools\scripts") | Out-Null
    Copy-Item (Join-Path $tools "scripts\*") (Join-Path $srcStage "tools\scripts") -Force
    # fetch-deps creates tools/downloads; build output folders are not included.
    $srcZip = Join-Path $dist "TinyTuyaUI-$version-source.zip"
    New-CleanZip $srcStage $srcZip
    Remove-Item -Recurse -Force $srcStage
}

# ---- 6. Checksums ----------------------------------------------------------
$sha = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
Set-Content -Path (Join-Path $dist "SHA256SUMS.txt") -Value "$sha  $archiveName.zip" -Encoding ASCII

# ---- 7. Ready-to-run test copy in app\ -------------------------------------
if (Test-Path $appOut) { Remove-Item -Recurse -Force $appOut }
New-Item -ItemType Directory -Force -Path $appOut | Out-Null
Copy-Item (Join-Path $stage "*") $appOut -Recurse -Force

$zipSize = [Math]::Round((Get-Item $zipPath).Length / 1MB, 2)
Write-Host "Release archive: $zipPath ($zipSize MB)"
Write-Host "SHA256: $sha"
Write-Host "Ready-to-run copy: $appOut"
