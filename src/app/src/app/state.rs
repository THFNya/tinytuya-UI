//! Application state, background request plumbing and business logic.

use crate::bridge::{self, BridgeHandle};
use crate::config::{self, log_line, Paths};
use crate::events::{UiEvent, UiSender};
use crate::exports;
use crate::i18n::{self, pick, Lang};
use crate::models::*;
use crate::runtime::{self, RuntimeInfo};
use crate::theme::{self, Palette};
use crate::update::{self, AppUpdateInfo, OverlayMeta, TinyUpdateInfo};
use crate::widgets::{Toast, ToastKind};
use crate::icon;
use chrono::Local;
use eframe::egui;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceTab {
    Overview,
    Dps,
    Commands,
    Exchange,
    Cloud,
    Raw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceFilter {
    All,
    Online,
    Offline,
}

/// Left-panel grouping: regular Wi-Fi devices, gateways (Wi-Fi hubs such as
/// Zigbee or IR/RF remotes), Zigbee sub-devices and other gateway children
/// (virtual IR/RF devices such as air conditioners added to an IR remote).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceGroup {
    All,
    Wifi,
    Gateways,
    Zigbee,
    OtherGateway,
}

/// Classified device kind used by the list, badges and card texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Wifi,
    Gateway,
    ZigbeeSub,
    OtherGatewaySub,
}

#[derive(Clone, Debug)]
pub struct MonitorChange {
    pub at: String,
    pub dp: String,
    pub old: Option<Value>,
    pub new: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct MonitorPending {
    pub req_id: u64,
    pub device_id: String,
    pub token: String,
    pub started: Instant,
    pub duration: u32,
    pub changes: Vec<MonitorChange>,
    pub updates: usize,
    pub connected: bool,
    pub stopping: bool,
    pub version_switched: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawDoc {
    Normalized,
    RawDevice,
    Spec,
    Functions,
    Properties,
    Status,
    Mapping,
    Export,
}

#[derive(Clone, Debug, Default)]
pub struct SyncState {
    pub req_id: u64,
    pub started: f64,
    pub total: usize,
    pub index: usize,
    pub current_name: String,
    pub got_first: bool,
}

#[derive(Clone, Debug)]
pub struct LocalPending {
    pub req_id: u64,
    pub device_id: String,
    pub action: String,
    pub started: f64,
}

#[derive(Clone, Debug)]
pub struct PendingDevice {
    pub req_id: u64,
    pub device_id: String,
}

#[derive(Clone, Debug)]
pub struct LogsPending {
    pub req_id: u64,
    pub device_id: String,
    pub days: u32,
}

#[derive(Clone, Debug, Default)]
pub struct CloudLogsView {
    pub logs: Vec<Value>,
    pub response: Option<Value>,
    pub days: u32,
    pub fetched_at: String,
    pub error: Option<BridgeErrorPayload>,
    pub show_raw: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CloudCmdView {
    pub pending: bool,
    pub sent: Option<Value>,
    pub response: Option<Value>,
    pub error: Option<BridgeErrorPayload>,
}

#[derive(Clone, Debug, Default)]
pub struct ValueEditorState {
    pub key: String,
    pub bool_val: bool,
    pub text: String,
    pub enum_val: String,
    pub json_text: String,
    pub error: Option<String>,
}

impl ValueEditorState {
    /// Re-initialise the editor when the target DP changes.
    pub fn sync(&mut self, item: &SchemaItem, prefill: Option<&Value>) -> bool {
        let key = format!("{}|{}", item.dp, item.code);
        if self.key != key {
            self.key = key;
            self.load(item, prefill);
            true
        } else {
            false
        }
    }

    pub fn load(&mut self, item: &SchemaItem, value: Option<&Value>) {
        self.error = None;
        let t = item.type_lower();
        match t.as_str() {
            "boolean" => self.bool_val = value.and_then(|v| v.as_bool()).unwrap_or(false),
            "integer" | "value" => {
                self.text = match value {
                    Some(Value::Number(n)) => n.to_string(),
                    Some(Value::String(s)) => s.clone(),
                    _ => item
                        .values
                        .get("min")
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "0".into()),
                };
            }
            "enum" => {
                let first = item
                    .values
                    .get("range")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                self.enum_val = value.and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(first);
            }
            "json" => {
                self.json_text = match value {
                    Some(v) => serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into()),
                    None => "{}".into(),
                };
            }
            _ => {
                self.text = match value {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
            }
        }
    }

    pub fn load_default(&mut self, item: &SchemaItem) {
        self.load(item, None);
    }

    pub fn parse(&self, item: &SchemaItem, lang: Lang) -> Result<Value, String> {
        let t = item.type_lower();
        match t.as_str() {
            "boolean" => Ok(Value::Bool(self.bool_val)),
            "integer" | "value" => {
                let raw = self.text.trim().replace(',', ".");
                if raw.is_empty() {
                    return Err(i18n::pick(lang, "Введите число", "Enter a number").into());
                }
                let value = if let Ok(i) = raw.parse::<i64>() {
                    Value::from(i)
                } else if let Ok(f) = raw.parse::<f64>() {
                    serde_json::Number::from_f64(f).map(Value::Number).ok_or_else(|| i18n::pick(lang, "Некорректное число", "Invalid number").to_string())?
                } else {
                    return Err(i18n::pick(lang, "Некорректное число", "Invalid number").into());
                };
                if let Some(n) = value.as_f64() {
                    let min = item.values.get("min").and_then(|v| v.as_f64());
                    let max = item.values.get("max").and_then(|v| v.as_f64());
                    if let Some(min) = min {
                        if n < min - 1e-9 {
                            return Err(format!("{} {} ({})", i18n::pick(lang, "Значение меньше минимального:", "Value is below minimum:"), min, n));
                        }
                    }
                    if let Some(max) = max {
                        if n > max + 1e-9 {
                            return Err(format!("{} {} ({})", i18n::pick(lang, "Значение больше максимального:", "Value exceeds maximum:"), max, n));
                        }
                    }
                }
                Ok(value)
            }
            "enum" => {
                if self.enum_val.is_empty() {
                    return Err(i18n::pick(lang, "Выберите значение из списка", "Choose a value").into());
                }
                Ok(Value::String(self.enum_val.clone()))
            }
            "json" => {
                let text = self.json_text.trim();
                if text.is_empty() {
                    return Err(i18n::pick(lang, "Введите JSON", "Enter JSON").into());
                }
                serde_json::from_str::<Value>(text).map_err(|e| format!("{}: {e}", i18n::pick(lang, "Некорректный JSON", "Invalid JSON")))
            }
            _ => Ok(Value::String(self.text.clone())),
        }
    }
}

#[derive(Deserialize, Default)]
struct DemoFile {
    #[serde(default)]
    fetched_at: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    devices: Vec<DeviceRecord>,
    #[serde(default)]
    overrides: HashMap<String, LocalSettings>,
    #[serde(default)]
    local_snapshots: HashMap<String, LocalSnapshot>,
}

pub struct AppInit {
    pub demo: bool,
    pub lang: Option<String>,
    pub theme: Option<String>,
}

pub struct App {
    pub paths: Paths,
    pub settings: Settings,
    pub lang: Lang,
    pub pal: Palette,
    pub api_secret: String,
    pub runtime: Option<RuntimeInfo>,
    pub runtime_error: Option<String>,
    pub bridge: Option<BridgeHandle>,
    pub bridge_ready: bool,
    pub bridge_starting: bool,
    pub bridge_started_at: Option<Instant>,
    pub bridge_gen: u64,
    pub bridge_info: Option<BridgeInfo>,
    pub bridge_error: Option<String>,
    pub bridge_stderr_tail: VecDeque<String>,
    pub overlay_rollback_tried: bool,
    pub pending_ping_after_install: Option<String>,
    pub ui_tx: UiSender,
    pub ui_rx: Receiver<UiEvent>,
    pub next_req_id: u64,
    pub cache: CacheFile,
    pub cache_dirty: bool,
    pub last_cache_flush: Instant,
    pub demo_mode: bool,
    pub real_cache_backup: Option<CacheFile>,
    pub demo_tick: u64,
    pub selected_device: Option<String>,
    pub tab: DeviceTab,
    pub search: String,
    pub filter: DeviceFilter,
    pub group_filter: DeviceGroup,
    pub selected_dp: Option<String>,
    pub dps_search: String,
    pub dps_writable_only: bool,
    pub show_key: bool,
    pub logo_tex: Option<egui::TextureHandle>,
    // onboarding / credentials form
    pub form_region: String,
    pub form_key: String,
    pub form_secret: String,
    pub form_device_id: String,
    pub form_show_secret: bool,
    pub form_error: Option<BridgeErrorPayload>,
    pub form_general_error: Option<String>,
    pub form_notice: Option<String>,
    pub show_help: bool,
    // requests
    pub ping_req: Option<u64>,
    pub sync_req: Option<SyncState>,
    pub sync_error: Option<BridgeErrorPayload>,
    pub discover_req: Option<u64>,
    pub find_req: Option<PendingDevice>,
    pub local_req: Option<LocalPending>,
    pub monitor_req: Option<MonitorPending>,
    pub monitor_seconds: u32,
    pub refresh_reqs: HashMap<u64, String>,
    pub refresh_errors: HashMap<String, String>,
    pub cloud_status_req: Option<PendingDevice>,
    pub cloud_cmd_req: Option<u64>,
    pub logs_req: Option<LogsPending>,
    pub last_discover_at: Option<String>,
    // local / command UI
    pub cmd_dp: String,
    pub cmd_editor: ValueEditorState,
    pub cloud_dp: String,
    pub cloud_editor: ValueEditorState,
    pub dp_editor: ValueEditorState,
    pub raw_multi_json: String,
    pub raw_multi_error: Option<String>,
    pub local_last: HashMap<String, LocalResult>,
    pub sessions: HashMap<String, Vec<ExchangeSession>>,
    pub exchange_first_open: bool,
    pub cloud_cmd_view: CloudCmdView,
    pub cloud_logs: HashMap<String, CloudLogsView>,
    pub logs_days: u32,
    // raw tab
    pub raw_doc: RawDoc,
    pub raw_key: String,
    pub raw_text: String,
    // updates
    pub tinytuya_update: Option<TinyUpdateInfo>,
    pub tinytuya_check_error: Option<String>,
    pub tinytuya_checking: bool,
    pub tinytuya_installing: bool,
    pub tinytuya_install_error: Option<String>,
    pub tinytuya_check_auto: bool,
    pub auto_check_in_progress: bool,
    pub tinytuya_notes_open: bool,
    pub overlay_meta: Option<OverlayMeta>,
    pub app_update: Option<AppUpdateInfo>,
    pub app_check_error: Option<String>,
    pub app_checking: bool,
    pub app_installing: bool,
    pub app_install_error: Option<String>,
    pub app_auto_checked: bool,
    pub app_notes_open: bool,
    pub app_exit_pending: bool,
    // settings window
    pub settings_open: bool,
    pub confirm_clear_creds: bool,
    pub confirm_remove_overlay: bool,
    pub settings_creds_dirty_msg: Option<String>,
    // misc
    pub toasts: Vec<Toast>,
    pub last_tick: Instant,
    pub last_auto_check_scan: Instant,
    pub auto_checked_once: bool,
    pub startup_sync_requested: bool,
    pub form_edited: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Paths, init: AppInit) -> Self {
        let mut settings = config::load_settings(&paths);
        if let Some(l) = init.lang {
            settings.language = if l.eq_ignore_ascii_case("en") { "en".into() } else { "ru".into() };
        }
        if let Some(t) = init.theme {
            settings.theme = if t.eq_ignore_ascii_case("light") { "light".into() } else { "dark".into() };
        }
        let lang = Lang::from_code(&settings.language);
        i18n::set_current_lang(lang);
        let pal = theme::palette(settings.theme == "dark");
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &pal);

        let api_secret = settings
            .credentials
            .as_ref()
            .and_then(|c| config::credentials_secret(c).ok())
            .unwrap_or_default();
        let mut cache = config::load_cache(&paths);
        if cache.version == 0 && cache.region.is_empty() {
            if let Some(c) = &settings.credentials {
                cache.region = c.region.clone();
            }
        }
        let selected_device = if cache.devices.iter().any(|d| d.id == settings.selected_device) {
            Some(settings.selected_device.clone())
        } else {
            cache.devices.first().map(|d| d.id.clone())
        };

        let (ui_tx_raw, ui_rx) = mpsc::channel::<UiEvent>();
        let ui_tx = UiSender::new(ui_tx_raw, cc.egui_ctx.clone());

        let overlay_meta = update::overlay_meta(&paths);
        let (region, key, device_id) = match &settings.credentials {
            Some(c) => (c.region.clone(), c.api_key.clone(), c.api_device_id.clone()),
            None => ("eu".to_string(), String::new(), String::new()),
        };

        let mut app = Self {
            paths,
            lang,
            pal,
            show_key: !settings.hide_key,
            form_region: region,
            form_key: key,
            form_secret: api_secret.clone(),
            form_device_id: device_id,
            form_show_secret: false,
            settings,
            api_secret,
            runtime: None,
            runtime_error: None,
            bridge: None,
            bridge_ready: false,
            bridge_starting: false,
            bridge_started_at: None,
            bridge_gen: 0,
            bridge_info: None,
            bridge_error: None,
            bridge_stderr_tail: VecDeque::new(),
            overlay_rollback_tried: false,
            pending_ping_after_install: None,
            ui_tx,
            ui_rx,
            next_req_id: 1,
            cache,
            cache_dirty: false,
            last_cache_flush: Instant::now(),
            demo_mode: false,
            real_cache_backup: None,
            demo_tick: 0,
            selected_device,
            tab: DeviceTab::Overview,
            search: String::new(),
            filter: DeviceFilter::All,
            group_filter: DeviceGroup::All,
            selected_dp: None,
            dps_search: String::new(),
            dps_writable_only: false,
            logo_tex: None,
            form_error: None,
            form_general_error: None,
            form_notice: None,
            show_help: false,
            ping_req: None,
            sync_req: None,
            sync_error: None,
            discover_req: None,
            find_req: None,
            local_req: None,
            monitor_req: None,
            monitor_seconds: 30,
            refresh_reqs: HashMap::new(),
            refresh_errors: HashMap::new(),
            cloud_status_req: None,
            cloud_cmd_req: None,
            logs_req: None,
            last_discover_at: None,
            cmd_dp: String::new(),
            cmd_editor: ValueEditorState::default(),
            cloud_dp: String::new(),
            cloud_editor: ValueEditorState::default(),
            dp_editor: ValueEditorState::default(),
            raw_multi_json: "{}".into(),
            raw_multi_error: None,
            local_last: HashMap::new(),
            sessions: HashMap::new(),
            exchange_first_open: true,
            cloud_cmd_view: CloudCmdView::default(),
            cloud_logs: HashMap::new(),
            logs_days: 1,
            raw_doc: RawDoc::Normalized,
            raw_key: String::new(),
            raw_text: String::new(),
            tinytuya_update: None,
            tinytuya_check_error: None,
            tinytuya_checking: false,
            tinytuya_installing: false,
            tinytuya_install_error: None,
            tinytuya_check_auto: false,
            auto_check_in_progress: false,
            tinytuya_notes_open: false,
            overlay_meta,
            app_update: None,
            app_check_error: None,
            app_checking: false,
            app_installing: false,
            app_install_error: None,
            app_auto_checked: false,
            app_notes_open: false,
            app_exit_pending: false,
            settings_open: false,
            confirm_clear_creds: false,
            confirm_remove_overlay: false,
            settings_creds_dirty_msg: None,
            toasts: Vec::new(),
            last_tick: Instant::now(),
            last_auto_check_scan: Instant::now(),
            auto_checked_once: false,
            startup_sync_requested: false,
            form_edited: false,
        };
        // Logo texture for the UI (drawn procedurally, same artwork as the exe icon).
        let (rgba, w, h) = icon::rgba_icon(96);
        let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        app.logo_tex = Some(cc.egui_ctx.load_texture("app_logo", color_image, egui::TextureOptions::LINEAR));

        app.start_bridge_and_ping();
        if init.demo {
            app.enter_demo(false);
        }
        app
    }

    // ------------------------------------------------------------------
    // Runtime / bridge lifecycle
    // ------------------------------------------------------------------

    pub fn start_bridge_and_ping(&mut self) {
        self.runtime_error = None;
        match runtime::ensure_runtime(&self.paths) {
            Ok(rt) => {
                let handle = bridge::spawn(rt.clone(), self.paths.clone(), self.ui_tx.clone());
                self.runtime = Some(rt);
                self.bridge = Some(handle);
                self.bridge_ready = false;
                self.bridge_starting = true;
                self.bridge_error = None;
                self.bridge_stderr_tail.clear();
                self.bridge_gen = 0;
                self.bridge_started_at = Some(Instant::now());
                self.ping_req = None;
                self.send_ping();
            }
            Err(e) => {
                log_line(&format!("runtime error: {e}"));
                self.runtime_error = Some(e);
                self.bridge_starting = false;
            }
        }
    }

    pub fn restart_bridge(&mut self) {
        self.bridge_ready = false;
        self.bridge_starting = true;
        self.bridge_error = None;
        self.bridge_err_tail_clear();
        // Invalidate the current generation so late exit notifications from the
        // process we are replacing are ignored.
        self.bridge_gen = 0;
        self.bridge_started_at = Some(Instant::now());
        if let Some(b) = &self.bridge {
            b.restart();
            // Queue a fresh ping right behind the restart: the worker starts the new
            // child synchronously before it writes this request.
            self.ping_req = None;
            self.send_ping();
        } else {
            self.start_bridge_and_ping();
        }
    }

    fn bridge_err_tail_clear(&mut self) {
        self.bridge_stderr_tail.clear();
    }

    pub fn send_ping(&mut self) {
        let id = self.send("ping", json!({}));
        self.ping_req = Some(id);
    }

    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_req_id;
        self.next_req_id += 1;
        if let Some(b) = &self.bridge {
            b.request(id, method, params);
        }
        id
    }

    pub fn tinytuya_version(&self) -> String {
        self.bridge_info.as_ref().map(|i| i.tinytuya_version.clone()).unwrap_or_else(|| "—".into())
    }

    pub fn overlay_active(&self) -> bool {
        self.bridge_info.as_ref().map(|i| i.tinytuya_overlay).unwrap_or(false)
    }

    // ------------------------------------------------------------------
    // Small UI helpers
    // ------------------------------------------------------------------

    pub fn tr(&self, ru: &'static str, en: &'static str) -> &'static str {
        i18n::pick(self.lang, ru, en)
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast { text: text.into(), kind, created: Instant::now() });
        if self.toasts.len() > 5 {
            let excess = self.toasts.len() - 5;
            self.toasts.drain(0..excess);
        }
    }

    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        self.pal = theme::palette(self.settings.theme == "dark");
        theme::apply(ctx, &self.pal);
    }

    pub fn set_language(&mut self, ctx: &egui::Context, lang: Lang) {
        if self.lang != lang {
            self.lang = lang;
            i18n::set_current_lang(lang);
            self.settings.language = lang.code().to_string();
            self.raw_key.clear();
            let _ = config::save_settings(&self.paths, &self.settings);
            self.apply_theme(ctx);
        }
    }

    pub fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.settings.theme = if self.settings.theme == "dark" { "light".into() } else { "dark".into() };
        let _ = config::save_settings(&self.paths, &self.settings);
        self.apply_theme(ctx);
    }

    pub fn save_settings_now(&mut self) {
        if let Err(e) = config::save_settings(&self.paths, &self.settings) {
            log_line(&format!("save settings failed: {e}"));
            self.toast(e, ToastKind::Error);
        }
    }

    pub fn has_active_tasks(&self) -> bool {
        self.sync_req.is_some()
            || self.local_req.is_some()
            || self.monitor_req.is_some()
            || self.discover_req.is_some()
            || self.find_req.is_some()
            || self.cloud_status_req.is_some()
            || self.cloud_cmd_req.is_some()
            || self.logs_req.is_some()
            || !self.refresh_reqs.is_empty()
            || self.tinytuya_checking
            || self.tinytuya_installing
            || self.app_checking
            || self.app_installing
            || (!self.bridge_ready && self.bridge_error.is_none() && self.runtime_error.is_none())
    }

    pub fn mark_cache_dirty(&mut self) {
        self.cache_dirty = true;
    }

    pub fn flush_cache_now(&mut self) {
        if !self.cache_dirty || self.demo_mode {
            self.cache_dirty = false;
            return;
        }
        self.cache.version = 1;
        self.cache.overrides = std::mem::take(&mut self.cache.overrides);
        if let Err(e) = config::save_cache(&self.paths, &self.cache) {
            log_line(&format!("save cache failed: {e}"));
        }
        self.cache_dirty = false;
        self.last_cache_flush = Instant::now();
    }

    pub fn copy_text(&mut self, ctx: &egui::Context, text: &str) {
        ctx.copy_text(text.to_string());
        self.toast(self.tr("Скопировано в буфер обмена", "Copied to clipboard"), ToastKind::Info);
    }

    pub fn has_credentials(&self) -> bool {
        self.settings.credentials.is_some() && !self.api_secret.is_empty()
    }

    pub fn creds_json(&self) -> Option<Value> {
        let c = self.settings.credentials.as_ref()?;
        Some(json!({
            "region": c.region,
            "api_key": c.api_key,
            "api_secret": self.api_secret,
            "api_device_id": c.api_device_id,
        }))
    }

    pub fn find_device(&self, id: &str) -> Option<&DeviceRecord> {
        self.cache.devices.iter().find(|d| d.id == id)
    }

    /// Parent gateway record for a Zigbee/sub-device (matched by gateway_id).
    pub fn gateway_for(&self, device: &DeviceRecord) -> Option<&DeviceRecord> {
        let gid = device.gateway_id.trim();
        if gid.is_empty() {
            return None;
        }
        self.find_device(gid)
    }

    /// Number of child devices attached to this gateway (via `gateway_id`).
    pub fn gateway_children_count(&self, device: &DeviceRecord) -> usize {
        self.cache
            .devices
            .iter()
            .filter(|d| d.id != device.id && !d.gateway_id.trim().is_empty() && d.gateway_id.trim() == device.id)
            .count()
    }

    /// Backwards-compatible alias used by older UI code.
    pub fn zigbee_children_count(&self, device: &DeviceRecord) -> usize {
        self.gateway_children_count(device)
    }

    /// Gateway device: it is referenced as `gateway_id` by at least one other
    /// device, or its category is a known gateway category (Zigbee hub, IR/RF remote).
    pub fn is_gateway_device(&self, device: &DeviceRecord) -> bool {
        if device.via_gateway() {
            // A child device is not a gateway for itself even if its category looks similar.
            return false;
        }
        self.gateway_children_count(device) > 0 || device.is_gateway_category()
    }

    /// Zigbee or other (IR/RF virtual) child: classification uses the child's
    /// category (`infrared_*` = virtual IR device) and the parent gateway's
    /// category (`wnykq` = IR/RF remote; `wg2`/`wg`/`zigbee*` = Zigbee hub).
    pub fn gateway_child_kind(&self, device: &DeviceRecord) -> DeviceKind {
        if device.is_ir_virtual_category() {
            return DeviceKind::OtherGatewaySub;
        }
        let gateway = self.gateway_for(device);
        if let Some(gw) = gateway {
            if gw.is_ir_rf_gateway_category() {
                return DeviceKind::OtherGatewaySub;
            }
            if gw.is_zigbee_gateway_category() {
                return DeviceKind::ZigbeeSub;
            }
        }
        if device.is_ir_rf_gateway_category() {
            return DeviceKind::OtherGatewaySub;
        }
        // Tuya cloud does not expose an explicit "zigbee" flag: for a child with
        // node_id (CID) and no IR/RF marker, Zigbee is the reliable default.
        if !device.node_id.trim().is_empty() || device.sub {
            DeviceKind::ZigbeeSub
        } else {
            DeviceKind::OtherGatewaySub
        }
    }

    pub fn device_kind(&self, device: &DeviceRecord) -> DeviceKind {
        if self.is_gateway_device(device) {
            DeviceKind::Gateway
        } else if device.via_gateway() {
            self.gateway_child_kind(device)
        } else {
            DeviceKind::Wifi
        }
    }

    /// Human badge/subtitle for a gateway device ("IR/RF-шлюз", "Zigbee-шлюз" or "Шлюз").
    pub fn gateway_role_label(&self, device: &DeviceRecord) -> String {
        if device.is_ir_rf_gateway_category() {
            return pick(self.lang, "IR/RF-шлюз", "IR/RF gateway").to_string();
        }
        if device.is_zigbee_gateway_category() {
            return pick(self.lang, "Zigbee-шлюз", "Zigbee gateway").to_string();
        }
        let mut has_zigbee = false;
        let mut has_other = false;
        for d in self.cache.devices.iter().filter(|d| d.id != device.id && d.gateway_id.trim() == device.id) {
            match self.gateway_child_kind(d) {
                DeviceKind::ZigbeeSub => has_zigbee = true,
                DeviceKind::OtherGatewaySub => has_other = true,
                _ => {}
            }
        }
        if has_zigbee && !has_other {
            pick(self.lang, "Zigbee-шлюз", "Zigbee gateway").to_string()
        } else if has_other && !has_zigbee {
            pick(self.lang, "IR/RF-шлюз", "IR/RF gateway").to_string()
        } else {
            pick(self.lang, "Шлюз", "Gateway").to_string()
        }
    }

    pub fn selected(&self) -> Option<&DeviceRecord> {
        self.selected_device.as_deref().and_then(|id| self.find_device(id))
    }

    pub fn selected_snapshot(&self) -> Option<&LocalSnapshot> {
        self.selected_device.as_deref().and_then(|id| self.cache.local_snapshots.get(id))
    }

    pub fn snapshot_for(&self, id: &str) -> Option<&LocalSnapshot> {
        self.cache.local_snapshots.get(id)
    }

    /// IP to use for a device: manual override > discovered > cloud ip > last known ip.
    pub fn effective_address(&self, device: &DeviceRecord) -> String {
        if let Some(ov) = self.cache.overrides.get(&device.id) {
            if !ov.address.trim().is_empty() {
                return ov.address.trim().to_string();
            }
        }
        if let Some(d) = self.cache.discovered.get(&device.id) {
            if !d.ip.trim().is_empty() {
                return d.ip.trim().to_string();
            }
        }
        if !device.ip.trim().is_empty() {
            return device.ip.trim().to_string();
        }
        device.last_ip.trim().to_string()
    }

    pub fn ensure_override(&mut self, device_id: &str) -> &mut LocalSettings {
        let addr = self
            .find_device(device_id)
            .map(|d| {
                let fresh = d.ip.clone();
                let last = d.last_ip.clone();
                (fresh, last)
            })
            .unwrap_or_default();
        let discovered_ip = self.cache.discovered.get(device_id).map(|d| d.ip.clone()).unwrap_or_default();
        let entry = self.cache.overrides.entry(device_id.to_string()).or_default();
        if entry.address.trim().is_empty() {
            entry.address = if !discovered_ip.is_empty() {
                discovered_ip
            } else if !addr.0.is_empty() {
                addr.0
            } else {
                addr.1
            };
        }
        if entry.timeout <= 0.0 {
            entry.timeout = default_timeout();
        }
        if entry.retries == 0 {
            entry.retries = default_retries();
        }
        if entry.port == 0 {
            entry.port = default_port();
        }
        entry
    }

    /// Protocol version to use for a device: explicit override, then cloud version,
    /// then the version reported by LAN discovery, then 3.3 as a last resort.
    pub fn effective_version_for(&self, device: &DeviceRecord) -> String {
        if let Some(ov) = self.cache.overrides.get(&device.id) {
            let v = ov.version.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
        if !device.version.trim().is_empty() {
            return device.version.trim().to_string();
        }
        if let Some(d) = self.cache.discovered.get(&device.id) {
            let v = d.version.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
        "3.3".to_string()
    }

    /// Online state used by the device list and header badges.  A device that was
    /// not found by the latest manual LAN discovery is treated as offline even if
    /// the cloud still reports it online (cloud status can be stale).
    pub fn online_state(&self, device: &DeviceRecord) -> Option<bool> {
        if self.cache.lan_missing.contains_key(&device.id) {
            return Some(false);
        }
        device.online_cloud
    }

    pub fn local_params_for(&self, device: &DeviceRecord) -> (Value, LocalSettings) {
        let mut stored = self.cache.overrides.get(&device.id).cloned().unwrap_or_default();
        if stored.timeout <= 0.0 {
            stored.timeout = default_timeout();
        }
        if stored.retries == 0 {
            stored.retries = default_retries();
        }
        if stored.port == 0 {
            stored.port = default_port();
        }

        let mut fallbacks: Vec<String> = Vec::new();
        {
            let mut add = |raw: &str, version: &str| {
                let v = raw.trim().trim_start_matches(['v', 'V']).to_string();
                if matches!(v.as_str(), "3.1" | "3.2" | "3.3" | "3.4" | "3.5")
                    && v != version
                    && !fallbacks.contains(&v)
                {
                    fallbacks.push(v);
                }
            };
            // Candidate versions: LAN-discovered and cloud versions first, then the usual suspects.
            if device.via_gateway() {
                if let Some(gw) = self.gateway_for(device) {
                    let gw_version = self.effective_version_for(gw);
                    if let Some(d) = self.cache.discovered.get(&gw.id) {
                        add(&d.version, &gw_version);
                    }
                    add(&gw.version, &gw_version);
                    for v in ["3.4", "3.3", "3.5", "3.1"] {
                        add(v, &gw_version);
                    }
                }
            } else {
                let version = self.effective_version_for(device);
                if let Some(d) = self.cache.discovered.get(&device.id) {
                    add(&d.version, &version);
                }
                add(&device.version, &version);
                for v in ["3.4", "3.3", "3.5", "3.1"] {
                    add(v, &version);
                }
            }
        }
        fallbacks.truncate(3);

        if device.via_gateway() {
            // Zigbee/BLE sub-device: no own IP or local key.  Use the parent
            // gateway's address, key and protocol version, and address the child
            // by cid = node_id.  Timeout/retries/port still come from the stored
            // settings of the sub-device (defaults for a fresh entry).
            let gateway = self.gateway_for(device).cloned();
            let gw_id = if device.gateway_id.trim().is_empty() {
                gateway.as_ref().map(|g| g.id.clone()).unwrap_or_default()
            } else {
                device.gateway_id.trim().to_string()
            };
            let gw_key = gateway.as_ref().map(|g| g.local_key.clone()).unwrap_or_default();
            let gw_address = gateway
                .as_ref()
                .map(|g| self.effective_address(g))
                .unwrap_or_default();
            let gw_version = gateway
                .as_ref()
                .map(|g| self.effective_version_for(g))
                .unwrap_or_else(|| "3.3".to_string());
            let bridge_settings = json!({
                "address": gw_address,
                "version": gw_version,
                "timeout": stored.timeout,
                "retries": stored.retries,
                "port": stored.port,
                "preserve_spaces": stored.preserve_spaces,
            });
            let gateway_json = json!({
                "id": gw_id,
                "local_key": gw_key,
                "version": gw_version,
                "ip": gw_address,
            });
            let via_kind = match self.device_kind(device) {
                DeviceKind::OtherGatewaySub => "ir_rf",
                DeviceKind::ZigbeeSub => "zigbee",
                _ => "gateway",
            };
            let dev_json = json!({
                "id": device.id,
                "cid": device.node_id,
                "gateway_id": gw_id,
                "local_key": gateway.as_ref().map(|g| g.local_key.clone()).unwrap_or_default(),
                "version": gw_version,
                "ip": gw_address,
                "via_kind": via_kind,
            });
            return (
                json!({
                    "device": dev_json,
                    "settings": bridge_settings,
                    "gateway": gateway_json,
                    "fallback_versions": fallbacks,
                    "auto_version": true,
                }),
                stored,
            );
        }

        let address = if !stored.address.trim().is_empty() {
            stored.address.trim().to_string()
        } else {
            self.effective_address(device)
        };
        let version = self.effective_version_for(device);
        stored.address = address.clone();
        let bridge_settings = json!({
            "address": address,
            "version": version,
            "timeout": stored.timeout,
            "retries": stored.retries,
            "port": stored.port,
            "preserve_spaces": stored.preserve_spaces,
        });
        let dev_json = json!({
            "id": device.id,
            "local_key": device.local_key,
            "version": device.version,
            "ip": address,
        });
        (
            json!({
                "device": dev_json,
                "settings": bridge_settings,
                "fallback_versions": fallbacks,
                "auto_version": true,
            }),
            stored,
        )
    }

    pub fn device_for_local(&self, id: &str) -> Option<DeviceRecord> {
        self.find_device(id).cloned()
    }

    // ------------------------------------------------------------------
    // Demo mode
    // ------------------------------------------------------------------

    pub fn enter_demo(&mut self, backup: bool) {
        if !self.demo_mode && backup {
            self.real_cache_backup = Some(self.cache.clone());
        }
        let demo: DemoFile = serde_json::from_str(include_str!("../../resources/demo_data.json")).unwrap_or_default();
        let mut cache = CacheFile {
            version: 1,
            fetched_at: demo.fetched_at,
            region: demo.region,
            devices: demo.devices,
            overrides: demo.overrides,
            discovered: HashMap::new(),
            local_snapshots: demo.local_snapshots,
            raw_getdevices: None,
            lan_scan_at: String::new(),
            lan_missing: HashMap::new(),
        };
        for d in &cache.devices {
            cache.overrides.entry(d.id.clone()).or_insert_with(|| LocalSettings {
                address: if !d.ip.is_empty() { d.ip.clone() } else { d.last_ip.clone() },
                version: String::new(),
                ..Default::default()
            });
        }
        self.cache = cache;
        self.demo_mode = true;
        self.demo_tick = 0;
        self.selected_device = self.cache.devices.first().map(|d| d.id.clone());
        self.selected_dp = None;
        self.tab = DeviceTab::Overview;
        self.sync_req = None;
        self.sync_error = None;
        self.local_req = None;
        self.monitor_req = None;
        self.group_filter = DeviceGroup::All;
        self.sessions.clear();
        self.local_last.clear();
        self.cloud_logs.clear();
        self.cloud_cmd_view = CloudCmdView::default();
        self.raw_key.clear();
        self.toast(
            self.tr("Демо-режим: показаны вымышленные устройства", "Demo mode: showing fictional devices"),
            ToastKind::Info,
        );
    }

    pub fn exit_demo(&mut self) {
        if !self.demo_mode {
            return;
        }
        self.demo_mode = false;
        self.cache = self.real_cache_backup.take().unwrap_or_default();
        self.selected_device = if self.cache.devices.iter().any(|d| d.id == self.settings.selected_device) {
            Some(self.settings.selected_device.clone())
        } else {
            self.cache.devices.first().map(|d| d.id.clone())
        };
        self.sessions.clear();
        self.local_last.clear();
        self.cloud_logs.clear();
        self.cloud_cmd_view = CloudCmdView::default();
        self.raw_key.clear();
        self.selected_dp = None;
        self.monitor_req = None;
        self.tab = DeviceTab::Overview;
    }

    pub fn demo_local(&mut self, action: &str, dp: Option<&str>, value: Option<Value>, data: Option<Value>) {
        let Some(device_id) = self.selected_device.clone() else { return };
        let Some(device) = self.find_device(&device_id).cloned() else { return };
        self.demo_tick += 1;
        let tick = self.demo_tick;
        let now = Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
        let version = device.version.parse::<f64>().unwrap_or(3.3);
        let kind = self.device_kind(&device);
        let demo_dev_type = match kind {
            DeviceKind::ZigbeeSub => "zigbee",
            DeviceKind::OtherGatewaySub => "ir_rf",
            DeviceKind::Gateway | DeviceKind::Wifi => "default",
        };
        let address = if device.via_gateway() {
            self.gateway_for(&device)
                .map(|gw| self.effective_address(gw))
                .filter(|a| !a.trim().is_empty())
                .unwrap_or_else(|| "192.168.1.50".to_string())
        } else {
            self.effective_address(&device)
        };
        let version = if device.via_gateway() {
            self.gateway_for(&device)
                .and_then(|gw| self.effective_version_for(gw).parse::<f64>().ok())
                .unwrap_or(version)
        } else {
            version
        };
        let mut dps: HashMap<String, Value> = self
            .cache
            .local_snapshots
            .get(&device_id)
            .map(|s| s.dps.clone())
            .unwrap_or_default();
        if dps.is_empty() {
            for item in &device.schema {
                if let Some(v) = device.cloud_value(item) {
                    dps.insert(item.dp.clone(), v.clone());
                }
            }
        }
        let mut ok = true;
        let warning: Option<String> = None;
        let mut error: Option<LocalError> = None;
        let response: Value;
        let mut frames: Vec<ExchangeFrame> = Vec::new();
        let tx_cmd = |name: &str, cmd: i64, seqno: u64, len: u64| ExchangeFrame {
            t: now.clone(),
            dir: "tx".into(),
            frame_hex: format!("000055aa{:08x}{:08x}{:08x}", seqno, cmd, len - 16) + &"00".repeat((len as usize).saturating_sub(16) / 2),
            length_bytes: len,
            prefix: Some("0x000055AA".into()),
            seqno: Some(seqno),
            cmd: Some(cmd),
            cmd_name: name.into(),
            declared_length: Some(len - 16),
            body_hex: "…".into(),
            retcode: None,
        };
        let rx_status = |seqno: u64, len: u64| ExchangeFrame {
            t: now.clone(),
            dir: "rx".into(),
            frame_hex: format!("000055aa{:08x}{:08x}{:08x}", seqno, 8, len - 16) + &"00".repeat((len as usize).saturating_sub(16) / 2),
            length_bytes: len,
            prefix: Some("0x000055AA".into()),
            seqno: Some(seqno),
            cmd: Some(8),
            cmd_name: "STATUS".into(),
            declared_length: Some(len - 16),
            body_hex: "…".into(),
            retcode: Some(0),
        };
        match action {
            "set_value" => {
                if let (Some(dp), Some(val)) = (dp, value) {
                    dps.insert(dp.to_string(), val);
                }
                response = json!({"dps": dps, "t": 1767000000 + tick});
                frames.push(tx_cmd("CONTROL", 7, tick, 112));
                frames.push(rx_status(tick, 140));
            }
            "set_multiple" => {
                if let Some(Value::Object(map)) = data {
                    for (k, v) in map {
                        dps.insert(k, v);
                    }
                }
                response = json!({"dps": dps, "t": 1767000000 + tick});
                frames.push(tx_cmd("CONTROL", 7, tick, 124));
                frames.push(rx_status(tick, 140));
            }
            "heartbeat" => {
                response = Value::Null;
                frames.push(tx_cmd("HEART_BEAT", 9, tick, 44));
                frames.push(rx_status(tick, 44));
            }
            "updatedps" => {
                response = json!({"dps": dps, "t": 1767000000 + tick});
                frames.push(tx_cmd("UPDATEDPS", 18, tick, 84));
                frames.push(rx_status(tick, 140));
            }
            _ => {
                response = json!({"dps": dps, "t": 1767000000 + tick});
                frames.push(tx_cmd("DP_QUERY", 10, tick, 88));
                frames.push(rx_status(tick, 140));
            }
        }
        let _ = version;
        let result = LocalResult {
            action: action.to_string(),
            ok,
            response: Some(response),
            error: error.take(),
            warning,
            dps: dps.clone(),
            exchange: Exchange {
                frames,
                notes: vec![ExchangeNote {
                    t: now.clone(),
                    kind: "demo".into(),
                    message: "Demo mode: simulated wording".into(),
                    args: vec![],
                }],
            },
            effective: LocalEffective {
                address: address.clone(),
                version: Some(version),
                dev_type: demo_dev_type.into(),
                requested_version: Some(json!(version)),
                cmd_retcode: None,
                via_gateway: if device.via_gateway() {
                    Some(device.gateway_id.clone())
                } else {
                    None
                },
                cid: if device.via_gateway() {
                    Some(device.node_id.clone())
                } else {
                    None
                },
            },
            duration_ms: 0,
            finished_at: now.clone(),
            tried_versions: vec![format!("{version:.1}")],
            version_switched: false,
        };
        let _ = error;
        ok = true;
        let result = LocalResult { ok, ..result };
        self.apply_local_result(&device_id, result, true);
    }
}

/// Apply a local operation result to cache, snapshot and exchange sessions.
impl App {
    pub fn apply_local_result(&mut self, device_id: &str, result: LocalResult, simulated: bool) {
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let lang = self.lang;
        let error_summary = exports::local_error_summary(lang, &result.error);
        let address = result.effective.address.clone();
        let version = result.effective.version;
        let dev_type = result.effective.dev_type.clone();
        let ok = result.ok;

        if ok {
            // A successful local operation proves the device is reachable on the LAN.
            self.cache.lan_missing.remove(device_id);
        }

        // Remember a protocol version that worked after automatic fallback.
        if ok && result.version_switched {
            if let Some(v) = version {
                let vs = format!("{v:.1}");
                let entry = self.cache.overrides.entry(device_id.to_string()).or_default();
                entry.version = vs;
            }
        }

        // Remember the address that actually worked.
        if !address.is_empty() {
            if let Some(ov) = self.cache.overrides.get_mut(device_id) {
                if ov.address.trim().is_empty() || ok {
                    ov.address = address.clone();
                }
            } else {
                self.cache.overrides.insert(
                    device_id.to_string(),
                    LocalSettings { address: address.clone(), ..Default::default() },
                );
            }
        }

        // Update local snapshot.
        let snap = self.cache.local_snapshots.entry(device_id.to_string()).or_default();
        if result.action == "status" || result.action == "detect_dps" {
            snap.dps = result.dps.clone();
        } else {
            for (k, v) in &result.dps {
                snap.dps.insert(k.clone(), v.clone());
            }
        }
        snap.ok = ok;
        snap.at = now.clone();
        snap.address = address.clone();
        snap.version = version;
        snap.dev_type = dev_type.clone();
        snap.duration_ms = result.duration_ms;
        snap.error = error_summary.clone();

        let session = ExchangeSession {
            at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            action: result.action.clone(),
            target: format!("{}:{}", address, self.cache.overrides.get(device_id).map(|o| o.port).unwrap_or(default_port())),
            ok,
            duration_ms: result.duration_ms,
            effective_version: version,
            effective_dev_type: dev_type,
            error_summary,
            result: result.clone(),
        };
        let list = self.sessions.entry(device_id.to_string()).or_default();
        list.insert(0, session);
        list.truncate(40);
        self.exchange_first_open = true;
        self.local_last.insert(device_id.to_string(), result);
        if !simulated {
            self.mark_cache_dirty();
            self.flush_cache_now();
        }
    }

    /// Recompute effective address for a device after discovery; optionally save it.
    pub fn set_discovered_ip(&mut self, device_id: &str, ip: &str, version: &str, at: &str, overwrite: bool) {
        if ip.is_empty() {
            return;
        }
        self.cache.discovered.insert(
            device_id.to_string(),
            DiscoveredInfo { ip: ip.to_string(), version: version.to_string(), at: at.to_string() },
        );
        let discovered_version = version.trim().trim_start_matches(['v', 'V']).to_string();
        let valid_version = matches!(discovered_version.as_str(), "3.1" | "3.2" | "3.3" | "3.4" | "3.5");
        let device = self.find_device(device_id).cloned();
        if let Some(dev) = device {
            let cloud_ip = if dev.ip.is_empty() { dev.last_ip.clone() } else { dev.ip.clone() };
            let entry = self.cache.overrides.entry(device_id.to_string()).or_default();
            let current = entry.address.trim().to_string();
            if overwrite || current.is_empty() || current == cloud_ip || current == dev.last_ip {
                entry.address = ip.to_string();
            }
            // The version in the UDP broadcast comes straight from the device and is
            // more reliable than an empty cloud version or an old manual choice.
            if valid_version {
                entry.version = discovered_version;
            }
        }
        self.mark_cache_dirty();
    }

    pub fn update_device_local(&mut self, updated: DeviceRecord) {
        if let Some(existing) = self.cache.devices.iter_mut().find(|d| d.id == updated.id) {
            *existing = updated;
        } else {
            self.cache.devices.push(updated);
        }
    }
}
