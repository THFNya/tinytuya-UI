//! Paths, settings/cache persistence, logging and Windows DPAPI helpers.

use crate::models::{CacheFile, Credentials, Settings};
use chrono::Local;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Paths {
    pub data_dir: PathBuf,
}

impl Paths {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }
    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }
    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir.join("cache")
    }
    pub fn cache_file(&self) -> PathBuf {
        self.cache_dir().join("devices.json")
    }
    pub fn runtime_dir(&self) -> PathBuf {
        self.data_dir.join("runtime")
    }
    pub fn pylib_dir(&self) -> PathBuf {
        self.data_dir.join("pylib")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
    pub fn logs_file(&self) -> PathBuf {
        self.logs_dir().join("app.log")
    }
    pub fn bridge_log_file(&self) -> PathBuf {
        self.logs_dir().join("bridge.log")
    }
    pub fn updates_dir(&self) -> PathBuf {
        self.data_dir.join("updates")
    }
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(self.cache_dir())?;
        fs::create_dir_all(self.logs_dir())?;
        fs::create_dir_all(self.pylib_dir())?;
        fs::create_dir_all(self.updates_dir())?;
        Ok(())
    }
}

static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn init_logging(paths: &Paths) {
    let _ = paths.ensure_dirs();
    let file = paths.logs_file();
    if let Ok(meta) = fs::metadata(&file) {
        if meta.len() > 2_000_000 {
            let old = paths.logs_dir().join("app.old.log");
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&file, &old);
        }
    }
    let _ = LOG_FILE.set(file);
}

pub fn log_line(msg: &str) {
    let line = format!("{} {}\n", Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), msg);
    if let Some(path) = LOG_FILE.get() {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

/// Resolve the data directory: CLI flag, env override, %LOCALAPPDATA%\TinyTuyaUI.
pub fn resolve_data_dir(cli: Option<String>) -> PathBuf {
    if let Some(dir) = cli {
        let dir = dir.trim().trim_matches('"').to_string();
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(dir) = std::env::var("TINYTUYA_UI_DATA_DIR") {
        let dir = dir.trim().trim_matches('"').to_string();
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("TinyTuyaUI");
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("TinyTuyaUI");
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
}

pub fn load_settings(paths: &Paths) -> Settings {
    let file = paths.settings_file();
    match fs::read(&file) {
        Ok(bytes) => match serde_json::from_slice::<Settings>(&bytes) {
            Ok(mut s) => {
                if s.language != "en" && s.language != "ru" {
                    s.language = "ru".into();
                }
                if s.theme != "light" && s.theme != "dark" {
                    s.theme = "dark".into();
                }
                if s.window_w < 1000.0 {
                    s.window_w = 1360.0;
                }
                if s.window_h < 640.0 {
                    s.window_h = 860.0;
                }
                // v2: the app update repository is configured, so the previously
                // disabled-by-default startup check becomes enabled once.
                if s.version < 2 {
                    s.auto_check_app = true;
                    s.version = 2;
                }
                s
            }
            Err(e) => {
                log_line(&format!("settings.json parse error: {e}; using defaults"));
                let _ = fs::rename(&file, paths.data_dir.join("settings.broken.json"));
                Settings::default()
            }
        },
        Err(_) => Settings::default(),
    }
}

pub fn save_settings(paths: &Paths, settings: &Settings) -> Result<(), String> {
    let _ = paths.ensure_dirs();
    let file = paths.settings_file();
    let tmp = file.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&tmp, data).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &file).map_err(|e| format!("rename {}: {e}", file.display()))?;
    Ok(())
}

pub fn load_cache(paths: &Paths) -> CacheFile {
    let file = paths.cache_file();
    match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice::<CacheFile>(&bytes).unwrap_or_else(|e| {
            log_line(&format!("cache parse error: {e}; starting with empty cache"));
            CacheFile::default()
        }),
        Err(_) => CacheFile::default(),
    }
}

pub fn save_cache(paths: &Paths, cache: &CacheFile) -> Result<(), String> {
    let _ = paths.ensure_dirs();
    let file = paths.cache_file();
    let tmp = file.with_extension("json.tmp");
    let data = serde_json::to_vec(cache).map_err(|e| e.to_string())?;
    fs::write(&tmp, data).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &file).map_err(|e| format!("rename {}: {e}", file.display()))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Secret protection (Windows DPAPI, current-user scope)
// ---------------------------------------------------------------------------

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let t = text.trim();
    if t.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(t.len() / 2);
    let bytes = t.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// Encrypt the API secret for storage. On Windows this uses per-user DPAPI
/// (`CryptProtectData`); the result is tagged so decryption knows the format.
pub fn protect_secret(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    #[cfg(windows)]
    {
        if let Some(blob) = dpapi_protect(secret.as_bytes()) {
            return format!("dpapi:{}", to_hex(&blob));
        }
    }
    format!("raw:{}", to_hex(secret.as_bytes()))
}

pub fn unprotect_secret(stored: &str) -> Option<String> {
    if stored.is_empty() {
        return Some(String::new());
    }
    if let Some(hex) = stored.strip_prefix("dpapi:") {
        let blob = from_hex(hex)?;
        #[cfg(windows)]
        {
            let plain = dpapi_unprotect(&blob)?;
            return String::from_utf8(plain).ok();
        }
        #[cfg(not(windows))]
        {
            let _ = blob;
            return None;
        }
    }
    if let Some(hex) = stored.strip_prefix("raw:") {
        return String::from_utf8(from_hex(hex)?).ok();
    }
    // Legacy/plain value (should not normally happen).
    Some(stored.to_string())
}

pub fn credentials_secret(creds: &Credentials) -> Result<String, String> {
    unprotect_secret(&creds.api_secret_enc).ok_or_else(|| "Unable to decrypt stored API secret".to_string())
}

#[cfg(windows)]
fn dpapi_protect(plain: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN};
    use windows_sys::Win32::Foundation::LocalFree;

    let mut input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe {
        CryptProtectData(
            &mut input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return None;
    }
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Some(result)
}

#[cfg(windows)]
fn dpapi_unprotect(blob: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN};
    use windows_sys::Win32::Foundation::LocalFree;

    let mut input = CRYPT_INTEGER_BLOB { cbData: blob.len() as u32, pbData: blob.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe {
        CryptUnprotectData(
            &mut input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return None;
    }
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Some(result)
}

pub fn open_folder(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}
