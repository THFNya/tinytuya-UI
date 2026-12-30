//! Embedded Python runtime extraction and discovery of the bridge bundle.

use crate::config::{log_line, Paths};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug)]
pub struct RuntimeInfo {
    pub runtime_dir: PathBuf,
    pub python_exe: PathBuf,
}

/// Locate `components.zip`: env override, next to the exe, or in the dev tree.
pub fn find_components_zip() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TINYTUYA_UI_COMPONENTS") {
        let p = p.trim().trim_matches('"');
        if !p.is_empty() {
            let path = PathBuf::from(p);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("components.zip"));
            candidates.push(dir.join("release").join("components.zip"));
            // src/app/target/x86_64-pc-windows-gnu/{debug,release}/tinytuya_ui.exe
            if let Some(p1) = dir.parent() {
                if let Some(p2) = p1.parent() {
                    if let Some(p3) = p2.parent() {
                        if let Some(p4) = p3.parent() {
                            candidates.push(p2.join("release").join("components.zip"));
                            candidates.push(p3.join("release").join("components.zip"));
                            candidates.push(p4.join("release").join("components.zip"));
                        }
                    }
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("release").join("components.zip"));
        candidates.push(cwd.join("app").join("components.zip"));
        candidates.push(cwd.join("components.zip"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn key_files_present(runtime: &Path) -> bool {
    let checks = [
        runtime.join("python.exe"),
        runtime.join("bridge").join("tinytuya_ui_bridge").join("__main__.py"),
        runtime.join("Lib").join("site-packages").join("tinytuya").join("__init__.py"),
        runtime.join("Lib").join("site-packages").join("requests").join("__init__.py"),
        runtime.join("Lib").join("site-packages").join("cryptography").join("__init__.py"),
    ];
    checks.iter().all(|p| p.is_file())
}

/// Ensure the embedded Python runtime and bridge are extracted and return their paths.
pub fn ensure_runtime(paths: &Paths) -> Result<RuntimeInfo, String> {
    let zip_path = find_components_zip().ok_or_else(|| {
        "components.zip not found next to the executable. Rebuild the app with tools/scripts/build.ps1 or set TINYTUYA_UI_COMPONENTS.".to_string()
    })?;
    let meta = fs::metadata(&zip_path).map_err(|e| format!("components.zip metadata: {e}"))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let marker_value = format!("{}\n{}\n{}\n{}\n", env!("CARGO_PKG_VERSION"), zip_path.display(), meta.len(), modified);

    let runtime = paths.runtime_dir();
    let marker = runtime.join("bundle.marker");
    let up_to_date = marker.is_file()
        && fs::read_to_string(&marker).map(|s| s == marker_value).unwrap_or(false)
        && key_files_present(&runtime);

    if !up_to_date {
        log_line(&format!("extracting runtime bundle from {} to {}", zip_path.display(), runtime.display()));
        let _ = paths.ensure_dirs();
        if runtime.exists() {
            fs::remove_dir_all(&runtime).map_err(|e| format!("clear runtime dir {}: {e}", runtime.display()))?;
        }
        fs::create_dir_all(&runtime).map_err(|e| format!("create runtime dir: {e}"))?;
        let file = File::open(&zip_path).map_err(|e| format!("open components.zip: {e}"))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("read components.zip: {e}"))?;
        let mut files = 0u32;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
            let Some(rel) = entry.enclosed_name() else { continue };
            let out = runtime.join(&rel);
            if entry.is_dir() {
                fs::create_dir_all(&out).map_err(|e| format!("mkdir {}: {e}", out.display()))?;
                continue;
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
            }
            let mut dst = File::create(&out).map_err(|e| format!("create {}: {e}", out.display()))?;
            io::copy(&mut entry, &mut dst).map_err(|e| format!("extract {}: {e}", out.display()))?;
            files += 1;
        }
        if !key_files_present(&runtime) {
            let _ = fs::remove_dir_all(&runtime);
            return Err("components.zip does not contain the expected Python runtime/bridge files".to_string());
        }
        fs::write(&marker, marker_value).map_err(|e| format!("write runtime marker: {e}"))?;
        log_line(&format!("runtime ready: {files} files in {}", runtime.display()));
    }

    let python_exe = runtime.join("python.exe");
    Ok(RuntimeInfo { runtime_dir: runtime, python_exe })
}
