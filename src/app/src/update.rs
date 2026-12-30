//! Automatic updates:
//! * tinytuya library — GitHub releases of jasonacox/tinytuya, source overlay
//!   installed into `<data_dir>/pylib`, verified, with rollback.
//! * TinyTuya UI itself — GitHub releases of THFNya/tinytuya-UI: checks the
//!   latest release, downloads the win64 ZIP asset, verifies SHA256SUMS.txt when
//!   present and replaces the app files on restart through a helper copy.

use crate::config::{log_line, Paths};
use crate::events::{UiEvent, UiSender};
use crate::models::{GithubAsset, GithubRelease};
use crate::runtime::RuntimeInfo;
use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ===========================================================================
// GitHub repository for TinyTuya UI updates (owner/repo).
// Releases must contain an asset named TinyTuyaUI-<version>-win64.zip and,
// optionally, SHA256SUMS.txt with "<sha256>  <asset name>" lines.
// ===========================================================================
pub const APP_UPDATE_REPO: &str = "THFNya/tinytuya-UI";
/// Release assets are matched by this prefix and a `.zip` suffix.
pub const APP_UPDATE_ASSET_PREFIX: &str = "TinyTuyaUI-";
pub const APP_CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TINYTUYA_REPO: &str = "jasonacox/tinytuya";
const UA: &str = concat!("TinyTuyaUI/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    TinytuyaChecked(Result<TinyUpdateInfo, String>),
    TinytuyaInstallDone(Result<String, String>),
    AppChecked(Result<AppUpdateInfo, String>),
    AppStaged(Result<(), String>),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TinyUpdateInfo {
    pub current: String,
    pub latest: String,
    pub tag: String,
    pub newer: bool,
    pub release_url: String,
    pub published_at: String,
    pub notes: String,
    pub checked_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppUpdateInfo {
    pub configured: bool,
    pub repo: String,
    pub current: String,
    pub latest: String,
    pub tag: String,
    pub newer: bool,
    pub asset_name: String,
    pub asset_url: String,
    /// SHA256 of the ZIP asset from SHA256SUMS.txt (empty when the release has no checksum file).
    #[serde(default)]
    pub sha256: String,
    pub release_url: String,
    pub notes: String,
    pub checked_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OverlayMeta {
    pub version: String,
    pub tag: String,
    pub installed_at: String,
    pub source_url: String,
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn agent() -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(30))
        .user_agent(UA);
    if let Ok(connector) = ureq::native_tls::TlsConnector::new() {
        builder = builder.tls_connector(std::sync::Arc::new(connector));
    }
    builder.build()
}

fn github_api_base() -> String {
    std::env::var("TINYTUYA_UI_GITHUB_API_BASE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://api.github.com".to_string())
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let req = agent().get(url).set("Accept", "application/vnd.github+json").set("X-GitHub-Api-Version", "2022-11-28");
    let req = match std::env::var("GITHUB_TOKEN") {
        Ok(token) if !token.trim().is_empty() => req.set("Authorization", &format!("Bearer {}", token.trim())),
        _ => req,
    };
    let resp = req.call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("GitHub API HTTP {code}"),
        other => format!("GitHub API: {other}"),
    })?;
    let text = resp.into_string().map_err(|e| format!("GitHub API body: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("GitHub API JSON: {e}"))
}

fn gh_latest_release(repo: &str) -> Result<GithubRelease, String> {
    let url = format!("{}/repos/{repo}/releases/latest", github_api_base());
    let value = get_json(&url)?;
    serde_json::from_value::<GithubRelease>(value).map_err(|e| format!("GitHub release parse: {e}"))
}

fn download_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let resp = agent().get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("download HTTP {code}: {url}"),
        other => format!("download failed: {other}"),
    })?;
    let mut buf = Vec::new();
    let mut reader = resp.into_reader().take((max_bytes as u64) + 1);
    reader.read_to_end(&mut buf).map_err(|e| format!("download read: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!("download exceeds {} bytes", max_bytes));
    }
    Ok(buf)
}

pub fn normalize_version(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

fn version_parts(v: &str) -> Vec<u64> {
    normalize_version(v)
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0))
        .collect()
}

/// True when `a` is a newer semantic version than `b` (numeric dot comparison).
pub fn version_gt(a: &str, b: &str) -> bool {
    let pa = version_parts(a);
    let pb = version_parts(b);
    let len = pa.len().max(pb.len());
    for i in 0..len {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// tinytuya library updates
// ---------------------------------------------------------------------------

pub fn check_tinytuya(current: &str) -> Result<TinyUpdateInfo, String> {
    let rel = gh_latest_release(TINYTUYA_REPO)?;
    let latest = normalize_version(&rel.tag_name);
    if latest.is_empty() {
        return Err("GitHub release has an empty tag_name".to_string());
    }
    let notes = rel.body.unwrap_or_default();
    Ok(TinyUpdateInfo {
        current: normalize_version(current),
        latest: latest.clone(),
        tag: rel.tag_name.clone(),
        newer: version_gt(&latest, current),
        release_url: rel.html_url.unwrap_or_else(|| format!("https://github.com/{TINYTUYA_REPO}/releases")),
        published_at: rel.published_at.unwrap_or_default(),
        notes: notes.chars().take(3000).collect(),
        checked_at: now_secs(),
    })
}

fn safe_tag(tag: &str) -> Result<&str, String> {
    let t = tag.trim();
    if t.is_empty() || t.len() > 80 || !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return Err(format!("Refusing unsafe release tag: {tag:?}"));
    }
    Ok(t)
}

/// Install a newer tinytuya source package into `<data_dir>/pylib/tinytuya`.
/// The previous overlay (if any) is restored automatically when verification fails.
pub fn install_tinytuya_update(
    paths: &Paths,
    runtime: &RuntimeInfo,
    info: &TinyUpdateInfo,
) -> Result<String, String> {
    let tag = safe_tag(&info.tag)?;
    let url = format!("https://github.com/{TINYTUYA_REPO}/archive/refs/tags/{tag}.zip");
    log_line(&format!("tinytuya update: downloading {url}"));
    let bytes = download_bytes(&url, 40 * 1024 * 1024)?;
    let sha = hex_sha256(&bytes);
    log_line(&format!("tinytuya update: downloaded {} bytes sha256={sha}", bytes.len()));

    let _ = paths.ensure_dirs();
    let stamp = now_secs();
    let staging = paths.pylib_dir().join(format!("tinytuya.new-{stamp}"));
    let target = paths.pylib_dir().join("tinytuya");
    let backup = paths.pylib_dir().join(format!("tinytuya.old-{stamp}"));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    extract_tinytuya_package(&bytes, &staging)?;

    let mut had_previous = false;
    if target.exists() {
        if let Err(e) = fs::rename(&target, &backup) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("cannot move current overlay aside (close other app instances?): {e}"));
        }
        had_previous = true;
    }
    if let Err(e) = fs::rename(&staging, &target) {
        if had_previous {
            let _ = fs::rename(&backup, &target);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("cannot activate new tinytuya overlay: {e}"));
    }

    let meta = OverlayMeta {
        version: normalize_version(&info.latest),
        tag: tag.to_string(),
        installed_at: Local::now().to_rfc3339(),
        source_url: url.clone(),
    };
    let overlay_json = paths.pylib_dir().join("overlay.json");
    let previous_meta = fs::read(&overlay_json).ok();
    let _ = fs::write(&overlay_json, serde_json::to_vec_pretty(&meta).unwrap_or_default());

    match verify_tinytuya_import(runtime, paths) {
        Ok(version) => {
            if had_previous {
                let _ = fs::remove_dir_all(&backup);
            }
            log_line(&format!("tinytuya update installed: overlay version {version}"));
            Ok(version)
        }
        Err(err) => {
            log_line(&format!("tinytuya update verification failed: {err}; rolling back"));
            let _ = fs::remove_dir_all(&target);
            match &previous_meta {
                Some(bytes) => {
                    let _ = fs::write(&overlay_json, bytes);
                }
                None => {
                    let _ = fs::remove_file(&overlay_json);
                }
            }
            if had_previous {
                let _ = fs::rename(&backup, &target);
            }
            Err(format!("New tinytuya version failed to import and was rolled back: {err}"))
        }
    }
}

fn extract_tinytuya_package(zip_bytes: &[u8], out_dir: &Path) -> Result<(), String> {
    let reader = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("release archive is not a valid zip: {e}"))?;
    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let mut copied = 0u32;
    let mut found_package = false;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let comps: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
        // Expected layout: <top>/tinytuya/<paths...>
        let Some(pos) = comps.iter().position(|c| c == "tinytuya") else { continue };
        if pos == 0 || pos + 1 >= comps.len() {
            continue;
        }
        if comps.iter().any(|c| c == "__pycache__") || comps.last().map(|s| s.ends_with(".pyc")).unwrap_or(false) {
            continue;
        }
        let sub: PathBuf = comps[pos + 1..].iter().collect();
        let dest = out_dir.join(&sub);
        if entry.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| format!("mkdir {}: {e}", dest.display()))?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let mut f = File::create(&dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| format!("extract {}: {e}", dest.display()))?;
        copied += 1;
        found_package = true;
    }
    if !found_package || !out_dir.join("__init__.py").is_file() {
        let _ = fs::remove_dir_all(out_dir);
        return Err("tinytuya package was not found in the GitHub archive".to_string());
    }
    if !out_dir.join("Cloud.py").is_file() {
        let _ = fs::remove_dir_all(out_dir);
        return Err("tinytuya package in the archive has an unexpected layout (Cloud.py missing)".to_string());
    }
    log_line(&format!("tinytuya update: extracted {copied} files"));
    Ok(())
}

/// Run a short-lived Python process to confirm the overlay imports cleanly.
pub fn verify_tinytuya_import(runtime: &RuntimeInfo, paths: &Paths) -> Result<String, String> {
    let script = "import os,sys\np=os.environ.get('TINYTUYA_UI_PYLIB','')\nif p and os.path.isdir(p): sys.path.insert(0,p)\nimport tinytuya\nprint(tinytuya.__version__)\nprint(os.path.abspath(tinytuya.__file__))\n";
    let mut cmd = Command::new(&runtime.python_exe);
    cmd.args(["-X", "utf8", "-B", "-c", script])
        .current_dir(&runtime.runtime_dir)
        .env("TINYTUYA_UI_PYLIB", paths.pylib_dir())
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| format!("cannot start Python for verification: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: String = err.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
        return Err(format!("tinytuya import failed: {tail}"));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines();
    let version = lines.next().unwrap_or("").trim().to_string();
    if version.is_empty() {
        return Err("tinytuya import produced no version".to_string());
    }
    let file = lines.next().unwrap_or("").trim();
    let overlay_norm = norm_path(&paths.pylib_dir());
    let file_norm = norm_path(Path::new(file));
    if !file_norm.starts_with(&overlay_norm) {
        return Err(format!("tinytuya was imported from an unexpected location: {file}"));
    }
    Ok(version)
}

fn norm_path(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Remove the user overlay so the bundled tinytuya is used again.
pub fn remove_tinytuya_overlay(paths: &Paths) -> Result<(), String> {
    let pylib = paths.pylib_dir();
    let target = pylib.join("tinytuya");
    if target.exists() {
        fs::remove_dir_all(&target).map_err(|e| format!("remove {}: {e}", target.display()))?;
    }
    let _ = fs::remove_file(pylib.join("overlay.json"));
    if let Ok(entries) = fs::read_dir(&pylib) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("tinytuya.old-") || name.starts_with("tinytuya.new-") {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    let _ = fs::remove_dir_all(pylib.join("__pycache__"));
    Ok(())
}

pub fn overlay_meta(paths: &Paths) -> Option<OverlayMeta> {
    let data = fs::read(paths.pylib_dir().join("overlay.json")).ok()?;
    serde_json::from_slice(&data).ok()
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

// ---------------------------------------------------------------------------
// TinyTuya UI self-update (pipeline ready; repo placeholder above)
// ---------------------------------------------------------------------------

pub fn app_update_configured() -> bool {
    !APP_UPDATE_REPO.trim().is_empty() && APP_UPDATE_REPO.contains('/')
}

fn select_app_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    let mut zips: Vec<&GithubAsset> = assets
        .iter()
        .filter(|a| {
            let n = a.name.to_ascii_lowercase();
            !a.browser_download_url.is_empty()
                && n.starts_with(&APP_UPDATE_ASSET_PREFIX.to_ascii_lowercase())
                && n.ends_with(".zip")
                && !n.contains("source")
                && !n.contains("-src")
        })
        .collect();
    zips.sort_by_key(|a| {
        let n = a.name.to_ascii_lowercase();
        let score = if n.contains("win64") || n.contains("windows") { 0 } else { 1 };
        (score, a.name.clone())
    });
    zips.first().copied()
}

/// Parse SHA256SUMS.txt and return the hex digest for `asset_name`.
pub fn checksum_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else { continue };
        if name.trim_start_matches('*') == asset_name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn check_app_update() -> Result<AppUpdateInfo, String> {
    let mut info = AppUpdateInfo {
        configured: app_update_configured(),
        repo: APP_UPDATE_REPO.to_string(),
        current: APP_CURRENT_VERSION.to_string(),
        checked_at: now_secs(),
        ..Default::default()
    };
    if !info.configured {
        // Stub mode: no repository configured yet.
        return Ok(info);
    }
    let rel = match gh_latest_release(APP_UPDATE_REPO) {
        Ok(rel) => rel,
        Err(e) if e.contains("HTTP 404") => {
            return Err(format!(
                "В репозитории {APP_UPDATE_REPO} пока нет опубликованных релизов / No published releases in {APP_UPDATE_REPO} yet"
            ));
        }
        Err(e) => return Err(e),
    };
    info.latest = normalize_version(&rel.tag_name);
    info.tag = rel.tag_name.clone();
    info.newer = version_gt(&info.latest, APP_CURRENT_VERSION);
    info.release_url = rel.html_url.unwrap_or_else(|| format!("https://github.com/{APP_UPDATE_REPO}/releases"));
    info.notes = rel.body.unwrap_or_default().chars().take(3000).collect();
    if let Some(asset) = select_app_asset(&rel.assets) {
        info.asset_name = asset.name.clone();
        info.asset_url = asset.browser_download_url.clone();
    }
    // Optional checksum file: SHA256SUMS.txt with "<hex>  <asset name>" lines.
    if !info.asset_url.is_empty() {
        if let Some(sums) = rel.assets.iter().find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt")) {
            if let Ok(bytes) = download_bytes(&sums.browser_download_url, 256 * 1024) {
                let text = String::from_utf8_lossy(&bytes);
                if let Some(hash) = checksum_for_asset(&text, &info.asset_name) {
                    info.sha256 = hash;
                }
            }
        }
    }
    Ok(info)
}

/// Download, verify and stage the app update, then launch the helper copy of the
/// executable that waits for this process to exit and replaces the app files.
pub fn stage_app_update(paths: &Paths, info: &AppUpdateInfo) -> Result<(), String> {
    if !app_update_configured() {
        return Err("App update repository is not configured (APP_UPDATE_REPO is empty)".to_string());
    }
    if !info.newer || info.asset_url.is_empty() {
        return Err("No newer release asset available".to_string());
    }
    let bytes = download_bytes(&info.asset_url, 200 * 1024 * 1024)?;
    // New releases carry the parsed checksum in `sha256`; keep supporting the
    // legacy "SHA256:<hex>" marker in notes for older release metadata.
    let expected = if !info.sha256.trim().is_empty() {
        Some(info.sha256.trim().to_string())
    } else {
        info.notes
            .lines()
            .find_map(|l| l.strip_prefix("SHA256:"))
            .map(|s| s.trim().to_string())
    };
    if let Some(hash) = expected {
        let actual = hex_sha256(&bytes);
        if !actual.eq_ignore_ascii_case(&hash) {
            return Err(format!("SHA256 mismatch for {}: expected {hash}, got {actual}", info.asset_name));
        }
    }
    let updates = paths.updates_dir();
    let _ = fs::create_dir_all(&updates);
    let zip_path = updates.join("app-update.zip");
    fs::write(&zip_path, &bytes).map_err(|e| format!("write {}: {e}", zip_path.display()))?;

    let staging = updates.join("app-staging");
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|e| format!("clear staging: {e}"))?;
    }
    fs::create_dir_all(&staging).map_err(|e| format!("create staging: {e}"))?;
    extract_zip_to(&bytes, &staging)?;
    // Support archives that wrap everything in a single top-level folder.
    let root = find_staging_root(&staging).ok_or_else(|| "update archive has no TinyTuyaUI.exe".to_string())?;
    if !root.join("TinyTuyaUI.exe").is_file() || !root.join("components.zip").is_file() {
        return Err("update archive does not look like a TinyTuyaUI release (TinyTuyaUI.exe / components.zip missing)".to_string());
    }

    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let install_dir = exe.parent().ok_or_else(|| "cannot resolve install dir".to_string())?.to_path_buf();
    let helper = updates.join("TinyTuyaUI-updater.exe");
    fs::copy(&exe, &helper).map_err(|e| format!("copy updater helper: {e}"))?;
    let log_file = updates.join("updater.log");
    let mut cmd = Command::new(&helper);
    cmd.arg("--apply-update")
        .arg(&root)
        .arg(&install_dir)
        .arg(std::process::id().to_string())
        .arg(&log_file)
        .arg(&paths.data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map_err(|e| format!("start updater helper: {e}"))?;
    log_line(&format!("app update staged: {} -> {}", root.display(), install_dir.display()));
    Ok(())
}

fn extract_zip_to(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let reader = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("update archive is not a zip: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let out = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| format!("mkdir {}: {e}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let mut f = File::create(&out).map_err(|e| format!("create {}: {e}", out.display()))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| format!("extract {}: {e}", out.display()))?;
    }
    Ok(())
}

fn find_staging_root(staging: &Path) -> Option<PathBuf> {
    if staging.join("TinyTuyaUI.exe").is_file() {
        return Some(staging.to_path_buf());
    }
    let entries = fs::read_dir(staging).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && p.join("TinyTuyaUI.exe").is_file() {
            return Some(p);
        }
    }
    None
}

/// Helper mode entry point: wait for the old process to exit, copy staged files,
/// relaunch the app and return an exit code.
pub fn run_apply_update(args: &[String]) -> i32 {
    // args: --apply-update <staging> <install_dir> <pid> <log_file> [data_dir]
    let log_file = args.get(5).cloned().unwrap_or_default();
    let data_dir_arg = args.get(6).cloned().unwrap_or_default();
    let log = |msg: &str| {
        if !log_file.is_empty() {
            use std::io::Write as _;
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&log_file) {
                let _ = writeln!(f, "{} {}", Local::now().format("%Y-%m-%d %H:%M:%S"), msg);
            }
        }
    };
    let Some(staging) = args.get(2).map(PathBuf::from) else { return 2 };
    let Some(install_dir) = args.get(3).map(PathBuf::from) else { return 2 };
    let pid: u32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
    log(&format!("updater started: staging={} target={} pid={pid}", staging.display(), install_dir.display()));
    if pid != 0 {
        wait_for_pid_exit(pid, 60_000);
    }
    thread::sleep(Duration::from_millis(400));
    let updates_dir = staging.parent().map(|p| p.to_path_buf());
    let mut failed = false;
    if let Err(e) = copy_tree_over(&staging, &install_dir) {
        log(&format!("copy failed: {e}"));
        failed = true;
    }
    // Clean up staging and the downloaded archive (keep the updater helper until process exit).
    if !failed {
        let _ = fs::remove_dir_all(&staging);
        if let Some(dir) = updates_dir {
            let _ = fs::remove_file(dir.join("app-update.zip"));
        }
        log("update applied successfully");
    }
    let exe = install_dir.join("TinyTuyaUI.exe");
    if exe.is_file() {
        let mut relaunch = Command::new(&exe);
        relaunch.current_dir(&install_dir);
        if !data_dir_arg.trim().is_empty() {
            relaunch.arg("--data-dir").arg(&data_dir_arg);
        }
        if let Err(e) = relaunch.spawn() {
            log(&format!("relaunch failed: {e}"));
            return 1;
        }
    } else {
        log("relaunch skipped: TinyTuyaUI.exe not found in target");
        return 1;
    }
    if failed {
        1
    } else {
        0
    }
}

fn copy_tree_over(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("read_dir {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        if ft.is_dir() {
            copy_tree_over(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("copy {} -> {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            WaitForSingleObject(handle, timeout_ms);
            CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
fn wait_for_pid_exit(_pid: u32, _timeout_ms: u32) {
    thread::sleep(Duration::from_secs(2));
}

// ---------------------------------------------------------------------------
// Background task launchers
// ---------------------------------------------------------------------------

pub fn spawn_tinytuya_check(tx: UiSender, current: String) {
    thread::spawn(move || {
        tx.send(UiEvent::Update(UpdateEvent::TinytuyaChecked(check_tinytuya(&current))));
    });
}

pub fn spawn_tinytuya_install(tx: UiSender, paths: Paths, runtime: RuntimeInfo, info: TinyUpdateInfo) {
    thread::spawn(move || {
        let res = install_tinytuya_update(&paths, &runtime, &info);
        tx.send(UiEvent::Update(UpdateEvent::TinytuyaInstallDone(res)));
    });
}

pub fn spawn_app_check(tx: UiSender) {
    thread::spawn(move || {
        tx.send(UiEvent::Update(UpdateEvent::AppChecked(check_app_update())));
    });
}

pub fn spawn_app_install(tx: UiSender, paths: Paths, info: AppUpdateInfo) {
    thread::spawn(move || {
        let res = stage_app_update(&paths, &info);
        tx.send(UiEvent::Update(UpdateEvent::AppStaged(res)));
    });
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn version_comparison_works() {
        assert!(version_gt("1.22.0", "1.21.2"));
        assert!(version_gt("v1.23", "1.22.0"));
        assert!(version_gt("2.0.0", "1.99.99"));
        assert!(!version_gt("1.22.0", "1.22.0"));
        assert!(!version_gt("1.21.2", "1.22.0"));
        assert!(!version_gt("1.22.0", "1.22.0-beta"));
        assert!(version_gt("1.22.1", "1.22.0-beta"));
        assert_eq!(normalize_version(" v1.22.0 "), "1.22.0");
    }

    #[test]
    fn safe_tag_rejects_traversal() {
        assert!(safe_tag("v1.22.0").is_ok());
        assert!(safe_tag("v1.22.0-rc1").is_ok());
        assert!(safe_tag("../evil").is_err());
        assert!(safe_tag("v1/2").is_err());
        assert!(safe_tag("").is_err());
    }

    fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data.as_bytes()).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn extracts_only_the_tinytuya_package() {
        let zip_bytes = make_zip(&[
            ("tinytuya-9.9.9/README.md", "readme"),
            ("tinytuya-9.9.9/tinytuya/__init__.py", "VERSION = '9.9.9'"),
            ("tinytuya-9.9.9/tinytuya/Cloud.py", "# cloud"),
            ("tinytuya-9.9.9/tinytuya/core/XenonDevice.py", "# device"),
            ("tinytuya-9.9.9/tinytuya/__pycache__/Cloud.cpython-312.pyc", "junk"),
            ("tinytuya-9.9.9/other/ignored.py", "no"),
        ]);
        let dir = std::env::temp_dir().join(format!("ttui-test-extract-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        extract_tinytuya_package(&zip_bytes, &dir).unwrap();
        assert!(dir.join("__init__.py").is_file());
        assert!(dir.join("Cloud.py").is_file());
        assert!(dir.join("core").join("XenonDevice.py").is_file());
        assert!(!dir.join("__pycache__").exists());
        assert!(!dir.join("ignored.py").exists());
        assert!(!dir.join("README.md").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_archives_with_unexpected_layout() {
        let zip_bytes = make_zip(&[("tinytuya-9.9.9/tinytuya/__init__.py", "x")]);
        let dir = std::env::temp_dir().join(format!("ttui-test-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let err = extract_tinytuya_package(&zip_bytes, &dir).unwrap_err();
        assert!(err.contains("Cloud.py"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn app_update_is_configured_for_the_github_repo() {
        assert_eq!(APP_UPDATE_REPO, "THFNya/tinytuya-UI");
        assert!(app_update_configured());
        assert_eq!(normalize_version("v0.2.0"), "0.2.0");
        assert!(version_gt("0.2.0", APP_CURRENT_VERSION));
    }

    #[test]
    fn select_app_asset_prefers_win64_zip_and_ignores_source() {
        let assets = vec![
            GithubAsset { name: "TinyTuyaUI-0.2.0-source.zip".into(), browser_download_url: "https://example.invalid/source.zip".into(), size: 1 },
            GithubAsset { name: "TinyTuyaUI-0.2.0-win64.zip".into(), browser_download_url: "https://example.invalid/win64.zip".into(), size: 2 },
            GithubAsset { name: "SHA256SUMS.txt".into(), browser_download_url: "https://example.invalid/SHA256SUMS.txt".into(), size: 3 },
        ];
        let picked = select_app_asset(&assets).expect("asset");
        assert_eq!(picked.name, "TinyTuyaUI-0.2.0-win64.zip");
        // Only the source archive is present -> it must not be selected as the app update.
        assert!(select_app_asset(&assets[..1]).is_none());
    }

    #[test]
    fn checksum_for_asset_parses_sha256sums() {
        let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  TinyTuyaUI-0.1.0-win64.zip\n\
                    bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *TinyTuyaUI-0.2.0-win64.zip\n";
        assert_eq!(
            checksum_for_asset(text, "TinyTuyaUI-0.2.0-win64.zip").as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        assert_eq!(checksum_for_asset(text, "TinyTuyaUI-0.3.0-win64.zip"), None);
        assert_eq!(checksum_for_asset("not-a-hash  TinyTuyaUI-0.2.0-win64.zip", "TinyTuyaUI-0.2.0-win64.zip"), None);
    }

    #[test]
    fn stage_app_update_requires_newer_release_with_asset() {
        let paths = Paths::new(std::env::temp_dir().join("ttui-test-app-update"));
        let info = AppUpdateInfo {
            configured: true,
            newer: false,
            ..Default::default()
        };
        let err = stage_app_update(&paths, &info).unwrap_err();
        assert!(err.contains("No newer release asset"), "{err}");
    }

    /// Live network test: installs the given tinytuya tag from GitHub into a temp pylib
    /// using the real embedded runtime and verifies import. Run with:
    ///   set TINYTUYA_UI_TEST_RUNTIME_DIR=<...>\runtime
    ///   set TINYTUYA_UI_TEST_TAG=v1.22.0
    ///   cargo test live_overlay_install -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_overlay_install() {
        let runtime_dir = PathBuf::from(std::env::var("TINYTUYA_UI_TEST_RUNTIME_DIR").expect("TINYTUYA_UI_TEST_RUNTIME_DIR"));
        let tag = std::env::var("TINYTUYA_UI_TEST_TAG").unwrap_or_else(|_| "v1.22.0".to_string());
        let runtime = RuntimeInfo { python_exe: runtime_dir.join("python.exe"), runtime_dir };
        let data = std::env::temp_dir().join(format!("ttui-live-overlay-{}", std::process::id()));
        let paths = Paths::new(data);
        paths.ensure_dirs().unwrap();
        let info = TinyUpdateInfo {
            current: "0.0.1".into(),
            latest: normalize_version(&tag),
            tag: tag.clone(),
            newer: true,
            ..Default::default()
        };
        let version = install_tinytuya_update(&paths, &runtime, &info).expect("live install failed");
        eprintln!("installed overlay version: {version}");
        assert!(paths.pylib_dir().join("tinytuya").join("__init__.py").is_file());
        assert!(paths.pylib_dir().join("overlay.json").is_file());
        let meta = overlay_meta(&paths).unwrap();
        assert_eq!(meta.tag, tag);
        remove_tinytuya_overlay(&paths).unwrap();
        assert!(!paths.pylib_dir().join("tinytuya").exists());
        let _ = fs::remove_dir_all(&paths.data_dir);
    }
}
