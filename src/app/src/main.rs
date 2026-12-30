#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod app;
mod bridge;
mod catalog;
mod config;
mod events;
mod exports;
mod i18n;
mod icon;
mod models;
mod platform;
mod runtime;
mod theme;
mod update;
pub mod views;
mod widgets;

// Convenience re-export so submodules can use `crate::state::*`.
pub use app::state;

use app::state::{App, AppInit};
use std::path::PathBuf;
use std::sync::Arc;

fn parse_args() -> (Option<String>, AppInit) {
    let mut data_dir: Option<String> = None;
    let mut init = AppInit { demo: false, lang: None, theme: None };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => {
                data_dir = args.next();
            }
            "--demo" => init.demo = true,
            "--lang" => init.lang = args.next(),
            "--theme" => init.theme = args.next(),
            _ => {
                if let Some(v) = arg.strip_prefix("--data-dir=") {
                    data_dir = Some(v.to_string());
                } else if let Some(v) = arg.strip_prefix("--lang=") {
                    init.lang = Some(v.to_string());
                } else if let Some(v) = arg.strip_prefix("--theme=") {
                    init.theme = Some(v.to_string());
                }
            }
        }
    }
    (data_dir, init)
}

fn main() {
    // Self-update helper mode: copy staged files after the old process exits and relaunch.
    let all_args: Vec<String> = std::env::args().collect();
    if all_args.get(1).map(|s| s == "--apply-update").unwrap_or(false) {
        let code = update::run_apply_update(&all_args);
        std::process::exit(code);
    }

    let (data_dir_arg, init) = parse_args();
    let data_dir: PathBuf = config::resolve_data_dir(data_dir_arg);
    let paths = config::Paths::new(data_dir);
    if let Err(e) = paths.ensure_dirs() {
        platform::message_box_error(
            "TinyTuya UI",
            &format!("Не удалось создать папку данных {}: {e}", paths.data_dir.display()),
        );
        std::process::exit(1);
    }
    config::init_logging(&paths);
    config::log_line(&format!(
        "--- TinyTuya UI {} starting (data dir: {}) ---",
        update::APP_CURRENT_VERSION,
        paths.data_dir.display()
    ));

    let settings = config::load_settings(&paths);
    let inner = eframe::egui::vec2(settings.window_w.clamp(1000.0, 2400.0), settings.window_h.clamp(640.0, 1600.0));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("TinyTuya UI")
            .with_app_id("TinyTuyaUI")
            .with_inner_size(inner)
            .with_min_inner_size([1020.0, 660.0])
            .with_icon(Arc::new(icon::app_icon())),
        centered: true,
        vsync: true,
        ..Default::default()
    };

    let result = eframe::run_native(
        "TinyTuya UI",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, paths, init)))),
    );
    if let Err(e) = result {
        config::log_line(&format!("eframe fatal error: {e}"));
        platform::message_box_error("TinyTuya UI", &format!("Не удалось запустить графический интерфейс: {e}"));
        std::process::exit(1);
    }
}
