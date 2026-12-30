//! Small Windows-specific helpers (save dialog, open URL, message box).

use std::path::PathBuf;

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Native "Save as..." dialog. Returns `None` when the user cancels.
#[cfg(windows)]
pub fn save_file_dialog(default_name: &str, filter_label: &str, ext: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    };

    unsafe {
        // Ignore RPC_E_CHANGED_MODE if COM was already initialized with another model.
        let _ = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED as u32);
    }

    let mut file_buf: Vec<u16> = vec![0; 2048];
    for (i, ch) in default_name.encode_utf16().take(2046).enumerate() {
        file_buf[i] = ch;
    }
    let filter: Vec<u16> = format!("{filter_label} (*.{ext})\0*.{ext}\0\0").encode_utf16().collect();
    let ext_w = wide(ext);
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = std::ptr::null_mut();
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrDefExt = ext_w.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let s = String::from_utf16_lossy(&file_buf[..end]);
    if s.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

#[cfg(not(windows))]
pub fn save_file_dialog(default_name: &str, _filter_label: &str, _ext: &str) -> Option<PathBuf> {
    Some(PathBuf::from(default_name))
}

#[cfg(windows)]
pub fn open_url(url: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = wide("open");
    let target = wide(url);
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

#[cfg(not(windows))]
pub fn open_url(url: &str) {
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

#[cfg(windows)]
pub fn message_box_error(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let t = wide(title);
    let x = wide(text);
    unsafe {
        MessageBoxW(std::ptr::null_mut(), x.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(windows))]
pub fn message_box_error(_title: &str, text: &str) {
    eprintln!("{text}");
}

pub fn write_text_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text.as_bytes()).map_err(|e| format!("write {}: {e}", path.display()))
}
