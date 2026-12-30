//! Background request orchestration and event handling for the App.

use crate::config::{self, log_line};
use crate::events::UiEvent;
use crate::exports;
use crate::i18n::{self, pick};
use crate::models::*;
use crate::state::*;
use crate::update::{self, UpdateEvent};
use crate::widgets::ToastKind;
use eframe::egui;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn parse_result<T: DeserializeOwned>(value: Value) -> Result<T, BridgeErrorPayload> {
    serde_json::from_value::<T>(value).map_err(|e| BridgeErrorPayload {
        code: "bad_response".into(),
        message: format!("Unexpected bridge response: {e}"),
        hint: None,
        details: None,
        traceback: None,
    })
}

fn parse_error_payload(value: Option<Value>) -> BridgeErrorPayload {
    match value {
        Some(v) => serde_json::from_value::<BridgeErrorPayload>(v).unwrap_or(BridgeErrorPayload {
            code: "error".into(),
            message: "Unknown bridge error".into(),
            hint: None,
            details: None,
            traceback: None,
        }),
        None => BridgeErrorPayload { code: "error".into(), message: "Unknown bridge error".into(), hint: None, details: None, traceback: None },
    }
}

impl App {
    fn now_secs(&self) -> i64 {
        update::now_secs()
    }

    pub fn clear_form_errors(&mut self) {
        self.form_error = None;
        self.form_general_error = None;
        self.form_notice = None;
    }

    /// Validate the credential form and persist it. Returns true when saved.
    pub fn save_credentials_from_form(&mut self, start_sync: bool) -> bool {
        self.clear_form_errors();
        let region = self.form_region.trim().to_lowercase();
        let key = self.form_key.trim().to_string();
        let secret = self.form_secret.trim().to_string();
        let device_id = self.form_device_id.trim().to_string();
        if key.is_empty() || secret.is_empty() {
            self.form_general_error = Some(pick(self.lang, "Заполните API Access ID и API Access Secret", "Fill in the API Access ID and API Access Secret").into());
            return false;
        }
        let old = self.settings.credentials.clone();
        let changed = match &old {
            Some(c) => c.region != region || c.api_key != key || c.api_device_id != device_id || self.api_secret != secret,
            None => true,
        };
        self.settings.credentials = Some(Credentials {
            region: region.clone(),
            api_key: key,
            api_secret_enc: config::protect_secret(&secret),
            api_device_id: device_id,
        });
        self.api_secret = secret;
        if let Some(c) = self.settings.credentials.clone() {
            if changed && old.is_some() && !self.demo_mode {
                // Credentials changed: cached cloud data belongs to the old account/project.
                let keep_overrides = std::mem::take(&mut self.cache.overrides);
                let keep_discovered = std::mem::take(&mut self.cache.discovered);
                let keep_snapshots = std::mem::take(&mut self.cache.local_snapshots);
                self.cache = CacheFile { version: 1, region: c.region.clone(), overrides: keep_overrides, discovered: keep_discovered, local_snapshots: keep_snapshots, ..Default::default() };
                self.selected_device = None;
                self.mark_cache_dirty();
                self.flush_cache_now();
            }
            self.cache.region = c.region;
        }
        self.save_settings_now();
        log_line(&format!("credentials saved (region={region}, device_id_present={})", !self.settings.credentials.as_ref().map(|c| c.api_device_id.is_empty()).unwrap_or(true)));
        if start_sync {
            self.start_sync(false);
        }
        true
    }

    pub fn start_sync(&mut self, allow_without_creds: bool) {
        if let Some(s) = &self.sync_req {
            let _ = s;
            return;
        }
        let Some(creds) = self.creds_json() else {
            if !allow_without_creds {
                self.form_general_error = Some(pick(self.lang, "Сначала подключите облако Tuya", "Connect Tuya Cloud first").into());
            }
            return;
        };
        self.clear_form_errors();
        self.sync_error = None;
        let params = json!({
            "credentials": creds,
            "options": {"functions": true, "properties": true, "status": true, "online": true, "delay_ms": 0}
        });
        let id = self.send("cloud.sync", params);
        self.sync_req = Some(SyncState { req_id: id, ..Default::default() });
    }

    pub fn start_refresh_device(&mut self, device_id: &str) {
        let Some(creds) = self.creds_json() else { return };
        let Some(device) = self.find_device(device_id).cloned() else { return };
        if self.refresh_reqs.values().any(|v| v == device_id) {
            return;
        }
        let params = json!({
            "credentials": creds,
            "device": device,
            "options": {"functions": true, "properties": true, "status": true, "online": true}
        });
        let id = self.send("cloud.refresh_device", params);
        self.refresh_reqs.insert(id, device_id.to_string());
    }

    pub fn start_discover(&mut self, find_device_id: Option<String>) {
        if self.discover_req.is_some() || self.find_req.is_some() {
            return;
        }
        if self.demo_mode {
            let devices: Vec<DiscoveredDevice> = self
                .cache
                .devices
                .iter()
                .filter(|d| find_device_id.as_deref().map(|id| id == d.id).unwrap_or(true))
                .map(|d| DiscoveredDevice {
                    id: d.id.clone(),
                    ip: self.effective_address(d),
                    version: d.version.clone(),
                    product_key: d.product_id.clone(),
                    name: d.name.clone(),
                    mac: d.mac.clone(),
                    has_key: !d.local_key.is_empty(),
                })
                .collect();
            let result = DiscoverResult { devices, raw: json!({"demo": true}), duration_ms: 120, scantime: 0.3 };
            self.handle_discover_result(result, find_device_id);
            return;
        }
        let mut params = json!({"scantime": 5.0});
        if let Some(id) = &find_device_id {
            params["want_ids"] = json!([id]);
        }
        let req = self.send("local.discover", params);
        match find_device_id {
            Some(id) => self.find_req = Some(PendingDevice { req_id: req, device_id: id }),
            None => self.discover_req = Some(req),
        }
    }

    pub fn handle_discover_result(&mut self, result: DiscoverResult, find_id: Option<String>) {
        let at = exports::now_local();
        self.last_discover_at = Some(at.clone());
        self.discover_req = None;
        self.find_req = None;
        let mut known_found = 0usize;
        let mut selected_ip: Option<(String, String)> = None;
        let mut found_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for d in &result.devices {
            if self.find_device(&d.id).is_some() {
                self.set_discovered_ip(&d.id, &d.ip, &d.version, &at, true);
                known_found += 1;
                found_ids.insert(d.id.clone());
            }
            if let Some(fid) = &find_id {
                if fid == &d.id {
                    selected_ip = Some((d.ip.clone(), d.version.clone()));
                }
            }
        }
        self.cache.lan_scan_at = at.clone();

        // A full scan evaluates every non-sub device; a targeted "Find on LAN" only
        // evaluates that one device.  Devices that did not answer the UDP broadcast
        // are marked as offline locally (cloud "online" can stay stale for a while).
        let targets: Vec<String> = match &find_id {
            Some(fid) => vec![fid.clone()],
            None => self.cache.devices.iter().filter(|d| !d.via_gateway()).map(|d| d.id.clone()).collect(),
        };
        let missing_text = pick(
            self.lang,
            "Не найден в локальной сети при последнем поиске",
            "Not found on LAN during the last discovery",
        )
        .to_string();
        let mut returned_online = 0usize;
        for id in &targets {
            let Some(dev) = self.find_device(id).cloned() else { continue };
            if dev.via_gateway() {
                // Zigbee/BLE sub-devices do not answer UDP broadcasts directly (only their gateway does).
                continue;
            }
            if found_ids.contains(id) {
                let was_missing = self.cache.lan_missing.remove(id).is_some();
                if was_missing {
                    returned_online += 1;
                }
                let (ip, ver) = self
                    .cache
                    .discovered
                    .get(id)
                    .map(|d| (d.ip.clone(), d.version.clone()))
                    .unwrap_or_else(|| (self.effective_address(&dev), String::new()));
                let scan_at = at.clone();
                let duration = result.duration_ms;
                let snap = self.cache.local_snapshots.entry(id.clone()).or_default();
                snap.ok = true;
                snap.at = scan_at;
                snap.address = ip;
                if let Ok(v) = ver.trim().parse::<f64>() {
                    snap.version = Some(v);
                }
                snap.error = None;
                snap.duration_ms = duration;
            } else {
                let scan_at = at.clone();
                let duration = result.duration_ms;
                let err = missing_text.clone();
                {
                    let snap = self.cache.local_snapshots.entry(id.clone()).or_default();
                    snap.ok = false;
                    snap.at = scan_at;
                    snap.error = Some(err);
                    snap.dps.clear();
                    snap.duration_ms = duration;
                }
                self.cache.discovered.remove(id);
                self.cache.lan_missing.insert(id.clone(), at.clone());
            }
        }
        let missing_total = targets.iter().filter(|id| self.cache.lan_missing.contains_key(*id)).count();
        self.mark_cache_dirty();
        self.flush_cache_now();

        if let Some(fid) = find_id {
            let is_sub = self.find_device(&fid).map(|d| d.via_gateway()).unwrap_or(false);
            match selected_ip {
                Some((ip, ver)) => {
                    let name = self.find_device(&fid).map(|d| d.name.clone()).unwrap_or_default();
                    let mut msg = format!(
                        "{} {}: {} ({})",
                        name,
                        pick(self.lang, "— найден в сети, IP", "— found on LAN, IP"),
                        ip,
                        if ver.is_empty() { "?" } else { &ver }
                    );
                    if returned_online > 0 {
                        msg.push_str(&format!(" · {}", pick(self.lang, "снова в сети", "back online")));
                    }
                    self.toast(msg, ToastKind::Success);
                }
                None => {
                    let msg = if is_sub {
                        pick(
                            self.lang,
                            "Sub-устройство не отвечает на LAN-поиск напрямую — используется шлюз",
                            "A sub-device does not answer LAN discovery directly — it is reached via its gateway",
                        )
                    } else {
                        pick(
                            self.lang,
                            "Устройство не ответило на поиск в локальной сети — отмечено как не в сети",
                            "The device did not answer the LAN discovery — marked as offline",
                        )
                    };
                    self.toast(msg, ToastKind::Error);
                }
            }
        } else if result.devices.is_empty() {
            let msg = format!(
                "{}{}",
                pick(
                    self.lang,
                    "В локальной сети устройства не найдены (UDP 6666/6667 может быть заблокирован)",
                    "No devices found on the LAN (UDP 6666/6667 may be blocked)",
                ),
                if missing_total > 0 {
                    format!(" · {} {}", pick(self.lang, "не в сети", "offline"), missing_total)
                } else {
                    String::new()
                }
            );
            self.toast(msg, ToastKind::Error);
        } else {
            let unknown = result.devices.len().saturating_sub(known_found);
            let mut msg = format!("{}: {}", pick(self.lang, "Найдено устройств", "Devices found"), result.devices.len());
            if known_found > 0 {
                msg.push_str(&format!(", {} {}", known_found, pick(self.lang, "из списка облака", "from the cloud list")));
            }
            if unknown > 0 {
                msg.push_str(&format!(", {} {}", unknown, pick(self.lang, "неизвестных", "unknown")));
            }
            if missing_total > 0 {
                msg.push_str(&format!(", {} {}", pick(self.lang, "не найдено в LAN (не в сети)", "not found on LAN (offline)"), missing_total));
            }
            if returned_online > 0 {
                msg.push_str(&format!(", {} {}", pick(self.lang, "вернулись в сеть", "back online"), returned_online));
            }
            self.toast(msg, ToastKind::Success);
        }
    }

    /// Localized reason why local control of a gateway child (Zigbee or virtual
    /// IR/RF device) cannot start yet.
    pub fn gateway_child_not_ready_message(&self, device: &DeviceRecord) -> Option<String> {
        if !device.via_gateway() {
            return None;
        }
        if device.node_id.trim().is_empty() {
            return Some(pick(
                self.lang,
                "У дочернего устройства шлюза не указан node_id (CID). Обновите его карточку из облака.",
                "This gateway child has no node_id (CID). Refresh its card from the cloud.",
            )
            .to_string());
        }
        let Some(gw) = self.gateway_for(device) else {
            let gid = if device.gateway_id.trim().is_empty() { "—" } else { device.gateway_id.trim() };
            return Some(
                match self.lang {
                    crate::i18n::Lang::Ru => format!(
                        "Родительский шлюз {gid} не найден в списке устройств. Обновите список из облака — дочерние устройства управляются через шлюз."
                    ),
                    crate::i18n::Lang::En => format!(
                        "The parent gateway {gid} is not in the device list. Sync from the cloud — child devices are controlled through their gateway."
                    ),
                },
            );
        };
        let gw_name = if gw.name.trim().is_empty() { gw.id.as_str() } else { gw.name.trim() };
        if gw.local_key.trim().is_empty() {
            return Some(
                match self.lang {
                    crate::i18n::Lang::Ru => format!(
                        "У шлюза «{gw_name}» нет Local Key. Обновите карточку шлюза из облака."
                    ),
                    crate::i18n::Lang::En => format!(
                        "The gateway “{gw_name}” has no local key. Refresh the gateway card from the cloud."
                    ),
                },
            );
        }
        if self.effective_address(gw).trim().is_empty() {
            return Some(
                match self.lang {
                    crate::i18n::Lang::Ru => format!(
                        "Не указан IP-адрес шлюза «{gw_name}». Откройте карточку шлюза, укажите IP или найдите шлюз в локальной сети."
                    ),
                    crate::i18n::Lang::En => format!(
                        "The gateway “{gw_name}” has no IP address. Open the gateway card and enter its IP or find it on the LAN."
                    ),
                },
            );
        }
        None
    }

    pub fn start_local(&mut self, device_id: &str, action: &str, extra: Value) {
        if self.local_req.is_some() {
            return;
        }
        let Some(device) = self.find_device(device_id).cloned() else { return };
        if self.demo_mode {
            let dp = extra.get("dp").and_then(|v| v.as_str()).map(|s| s.to_string());
            let value = extra.get("value").cloned();
            let data = extra.get("data").cloned();
            self.demo_local(action, dp.as_deref(), value, data);
            return;
        }
        if let Some(msg) = self.gateway_child_not_ready_message(&device) {
            self.toast(msg, ToastKind::Error);
            return;
        }
        self.ensure_override(device_id);
        let (mut params, _stored) = self.local_params_for(&device);
        params["action"] = json!(action);
        if let (Some(dst), Some(src)) = (params.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let method = if action == "status" { "local.status" } else { "local.command" };
        let req = self.send(method, params);
        self.local_req = Some(LocalPending { req_id: req, device_id: device_id.to_string(), action: action.to_string(), started: 0.0 });
    }

    /// Start listening to the device's persistent local connection (captures
    /// pushed/changed DPs, including undocumented ones, into the Exchange tab).
    pub fn start_monitor(&mut self, device_id: &str) {
        if self.monitor_req.is_some() {
            return;
        }
        let Some(device) = self.find_device(device_id).cloned() else { return };
        if self.demo_mode {
            self.toast(
                pick(self.lang, "Прослушивание недоступно в демо-режиме", "Live monitoring is not available in demo mode"),
                ToastKind::Info,
            );
            return;
        }
        if self.local_req.is_some() {
            self.toast(
                pick(self.lang, "Дождитесь завершения текущей локальной операции", "Wait for the current local operation to finish"),
                ToastKind::Info,
            );
            return;
        }
        if let Some(msg) = self.gateway_child_not_ready_message(&device) {
            self.toast(msg, ToastKind::Error);
            return;
        }
        self.ensure_override(device_id);
        let (mut params, _stored) = self.local_params_for(&device);
        let duration = self.monitor_seconds.clamp(5, 300);
        let token = format!("{device_id}-{}", self.next_req_id);
        params["action"] = json!("monitor");
        params["duration"] = json!(duration);
        params["token"] = json!(token);
        let req = self.send("local.monitor", params);
        self.monitor_req = Some(MonitorPending {
            req_id: req,
            device_id: device_id.to_string(),
            token,
            started: Instant::now(),
            duration,
            changes: Vec::new(),
            updates: 0,
            connected: false,
            stopping: false,
            version_switched: false,
        });
    }

    pub fn stop_monitor(&mut self) {
        let Some(m) = self.monitor_req.as_mut() else { return };
        if m.stopping {
            return;
        }
        m.stopping = true;
        let token = m.token.clone();
        self.send("local.monitor_stop", json!({"token": token}));
    }

    pub fn start_local_status(&mut self, device_id: &str) {
        self.start_local(device_id, "status", json!({}));
    }

    pub fn start_local_set_value(&mut self, device_id: &str, dp: &str, value: Value, type_name: Option<&str>) {
        self.start_local(device_id, "set_value", json!({"dp": dp, "value": value, "type": type_name}));
    }

    pub fn start_cloud_command(&mut self, device_id: &str, code: &str, value: Value) {
        if self.cloud_cmd_req.is_some() {
            return;
        }
        let payload = json!({"commands": [{"code": code, "value": value}]});
        if self.demo_mode {
            self.cloud_cmd_view = CloudCmdView {
                pending: false,
                sent: Some(payload),
                response: Some(json!({"success": true, "result": true, "demo": true})),
                error: None,
            };
            self.toast(pick(self.lang, "Облачная команда отправлена (демо)", "Cloud command sent (demo)"), ToastKind::Success);
            return;
        }
        let Some(creds) = self.creds_json() else { return };
        let params = json!({"credentials": creds, "device_id": device_id, "payload": payload});
        let req = self.send("cloud.command", params);
        self.cloud_cmd_req = Some(req);
        self.cloud_cmd_view = CloudCmdView { pending: true, sent: Some(payload), response: None, error: None };
    }

    pub fn start_cloud_status(&mut self, device_id: &str) {
        if self.cloud_status_req.is_some() {
            return;
        }
        if self.demo_mode {
            self.toast(pick(self.lang, "Статус в демо-режиме не меняется", "Status does not change in demo mode"), ToastKind::Info);
            return;
        }
        let Some(creds) = self.creds_json() else { return };
        let req = self.send("cloud.status", json!({"credentials": creds, "device_id": device_id}));
        self.cloud_status_req = Some(PendingDevice { req_id: req, device_id: device_id.to_string() });
    }

    pub fn start_cloud_logs(&mut self, device_id: &str, days: u32) {
        if self.logs_req.is_some() {
            return;
        }
        if self.demo_mode {
            let logs = vec![
                json!({"event_id": "demo-1", "event_time": 1767000000000i64, "event_type": 7, "event_data": "{\"code\":\"switch_led\",\"value\":true}"}),
                json!({"event_id": "demo-2", "event_time": 1766996400000i64, "event_type": 7, "event_data": "{\"code\":\"bright_value\",\"value\":500}"}),
                json!({"event_id": "demo-3", "event_time": 1766992800000i64, "event_type": 1, "event_data": "{\"online\":true}"}),
            ];
            self.cloud_logs.insert(
                device_id.to_string(),
                CloudLogsView {
                    logs,
                    response: Some(json!({"success": true, "result": {"logs": [], "demo": true}})),
                    days,
                    fetched_at: exports::now_local(),
                    error: None,
                    show_raw: false,
                },
            );
            return;
        }
        let Some(creds) = self.creds_json() else { return };
        let req = self.send("cloud.logs", json!({"credentials": creds, "device_id": device_id, "days": days, "size": 100}));
        self.logs_req = Some(LogsPending { req_id: req, device_id: device_id.to_string(), days });
        let view = self.cloud_logs.entry(device_id.to_string()).or_default();
        view.error = None;
        view.days = days;
    }

    // ------------------------------------------------------------------
    // Updates
    // ------------------------------------------------------------------

    pub fn start_update_check(&mut self, auto: bool) {
        if self.tinytuya_checking || self.tinytuya_installing || !self.bridge_ready {
            return;
        }
        self.tinytuya_checking = true;
        self.tinytuya_check_auto = auto;
        self.auto_check_in_progress = auto;
        self.tinytuya_check_error = None;
        update::spawn_tinytuya_check(self.ui_tx.clone(), self.tinytuya_version());
    }

    pub fn start_update_install(&mut self) {
        if self.tinytuya_installing || self.tinytuya_checking {
            return;
        }
        let (Some(info), Some(runtime)) = (self.tinytuya_update.clone(), self.runtime.clone()) else {
            self.tinytuya_install_error = Some(pick(self.lang, "Нет данных об обновлении или окружении", "Update info or runtime is missing").into());
            return;
        };
        self.tinytuya_installing = true;
        self.tinytuya_install_error = None;
        update::spawn_tinytuya_install(self.ui_tx.clone(), self.paths.clone(), runtime, info);
    }

    pub fn remove_overlay_now(&mut self) {
        match update::remove_tinytuya_overlay(&self.paths) {
            Ok(()) => {
                log_line("tinytuya overlay removed; reverting to bundled version");
                self.overlay_meta = None;
                self.tinytuya_update = None;
                self.tinytuya_install_error = None;
                self.confirm_remove_overlay = false;
                self.pending_ping_after_install = None;
                self.restart_bridge();
                self.toast(pick(self.lang, "Обновление tinytuya удалено — используется встроенная версия", "tinytuya overlay removed — using the bundled version"), ToastKind::Info);
            }
            Err(e) => {
                self.tinytuya_install_error = Some(e.clone());
                self.toast(e, ToastKind::Error);
            }
        }
    }

    pub fn start_app_check(&mut self, _auto: bool) {
        if self.app_checking || self.app_installing {
            return;
        }
        self.app_checking = true;
        self.app_check_error = None;
        update::spawn_app_check(self.ui_tx.clone());
    }

    pub fn start_app_install(&mut self) {
        let Some(info) = self.app_update.clone() else { return };
        if self.app_installing || !info.configured || !info.newer || info.asset_url.is_empty() {
            return;
        }
        self.app_installing = true;
        self.app_install_error = None;
        update::spawn_app_install(self.ui_tx.clone(), self.paths.clone(), info);
    }

    // ------------------------------------------------------------------
    // Bridge event routing
    // ------------------------------------------------------------------

    pub fn handle_bridge_message(&mut self, ctx: &egui::Context, value: Value) {
        if value.get("event").is_some() {
            self.handle_bridge_event(value);
            return;
        }
        let Some(id) = value.get("id").and_then(|v| v.as_u64()) else { return };
        let ok = value.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let result = value.get("result").cloned().unwrap_or(Value::Null);
        let err = if ok { None } else { Some(parse_error_payload(value.get("error").cloned())) };

        // ping
        if self.ping_req == Some(id) {
            self.ping_req = None;
            self.handle_ping_result(ctx, ok, result, err);
            return;
        }
        // sync
        if self.sync_req.as_ref().map(|s| s.req_id) == Some(id) {
            self.handle_sync_result(ctx, ok, result, err);
            return;
        }
        // discover / find
        if self.discover_req == Some(id) || self.find_req.as_ref().map(|p| p.req_id) == Some(id) {
            let find_id = self.find_req.as_ref().filter(|p| p.req_id == id).map(|p| p.device_id.clone());
            self.discover_req = None;
            self.find_req = None;
            if let Some(e) = err {
                let t = i18n::describe_bridge_error(self.lang, &e);
                self.toast(format!("{}: {}", t.title, t.message), ToastKind::Error);
                return;
            }
            match parse_result::<DiscoverResult>(result) {
                Ok(res) => self.handle_discover_result(res, find_id),
                Err(e) => self.toast(e.message, ToastKind::Error),
            }
            return;
        }
        // local live monitor (persistent listener)
        if self.monitor_req.as_ref().map(|m| m.req_id) == Some(id) {
            let pending = self.monitor_req.take().unwrap();
            if let Some(e) = err {
                let t = i18n::describe_bridge_error(self.lang, &e);
                self.toast(format!("{}: {}", t.title, t.message), ToastKind::Error);
            } else {
                match parse_result::<LocalResult>(result) {
                    Ok(res) => {
                        let updates = res
                            .response
                            .as_ref()
                            .and_then(|v| v.get("updates"))
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let hidden = self
                            .find_device(&pending.device_id)
                            .map(|d| exports::hidden_dps(d, &res.dps).len())
                            .unwrap_or(0);
                        let cancelled = res.warning.as_deref() == Some("monitor_cancelled");
                        let switched = res.version_switched;
                        let ok = res.ok;
                        let summary = exports::local_error_summary(self.lang, &res.error);
                        self.apply_local_result(&pending.device_id, res, false);
                        if ok {
                            let msg = match self.lang {
                                crate::i18n::Lang::Ru => format!(
                                    "{}: обновлений — {updates}, скрытых DP — {hidden}{}",
                                    if cancelled { "Прослушивание остановлено" } else { "Прослушивание завершено" },
                                    if switched { " · протокол определён автоматически" } else { "" }
                                ),
                                crate::i18n::Lang::En => format!(
                                    "{}: {updates} update(s), undocumented DPs: {hidden}{}",
                                    if cancelled { "Listening stopped" } else { "Listening finished" },
                                    if switched { " · protocol detected automatically" } else { "" }
                                ),
                            };
                            self.toast(msg, ToastKind::Success);
                        } else if let Some(s) = summary {
                            self.toast(s, ToastKind::Error);
                        }
                    }
                    Err(e) => self.toast(e.message, ToastKind::Error),
                }
            }
            return;
        }
        // local
        if self.local_req.as_ref().map(|p| p.req_id) == Some(id) {
            let pending = self.local_req.take().unwrap();
            if let Some(e) = err {
                let t = i18n::describe_bridge_error(self.lang, &e);
                self.toast(format!("{}: {}", t.title, t.message), ToastKind::Error);
            } else {
                match parse_result::<LocalResult>(result) {
                    Ok(res) => {
                        let ok = res.ok;
                        let switched = res.version_switched;
                        let eff_version = res.effective.version;
                        let action = res.action.clone();
                        let summary = exports::local_error_summary(self.lang, &res.error);
                        self.apply_local_result(&pending.device_id, res, false);
                        if ok {
                            if switched {
                                let v = eff_version.map(|v| format!(" v{v:.1}")).unwrap_or_default();
                                self.toast(
                                    format!("{}:{v}", pick(self.lang, "Протокол определён автоматически", "Protocol detected automatically")),
                                    ToastKind::Success,
                                );
                            } else if action == "status" {
                                self.toast(pick(self.lang, "Опрос выполнен", "Poll completed"), ToastKind::Success);
                            } else {
                                self.toast(pick(self.lang, "Команда выполнена", "Command completed"), ToastKind::Success);
                            }
                        } else if let Some(s) = summary {
                            self.toast(s, ToastKind::Error);
                        }
                    }
                    Err(e) => self.toast(e.message, ToastKind::Error),
                }
            }
            return;
        }
        // refresh device
        if let Some(device_id) = self.refresh_reqs.remove(&id) {
            if let Some(e) = err {
                let t = i18n::describe_bridge_error(self.lang, &e);
                let mut text = format!("{}: {}", t.title, t.message);
                if let Some(h) = &t.hint {
                    text.push_str(&format!(" — {h}"));
                }
                self.refresh_errors.insert(device_id.clone(), text.clone());
                self.toast(text, ToastKind::Error);
            } else {
                self.refresh_errors.remove(&device_id);
                match parse_result::<CloudRefreshResult>(result) {
                    Ok(res) => {
                        let dev_id = res.device.id.clone();
                        self.update_device_local(res.device);
                        self.cache_dirty = true;
                        self.flush_cache_now();
                        self.toast(format!("{}: {}", pick(self.lang, "Данные устройства обновлены", "Device refreshed"), self.find_device(&dev_id).map(|d| d.name.clone()).unwrap_or(device_id)), ToastKind::Success);
                    }
                    Err(e) => self.toast(e.message, ToastKind::Error),
                }
            }
            return;
        }
        // cloud status
        if self.cloud_status_req.as_ref().map(|p| p.req_id) == Some(id) {
            let pending = self.cloud_status_req.take().unwrap();
            if let Some(e) = err {
                let t = i18n::describe_bridge_error(self.lang, &e);
                self.toast(format!("{}: {}", t.title, t.message), ToastKind::Error);
            } else if let Ok(v) = result.as_object().cloned().map(Value::Object).ok_or(()) {
                let online = v.get("online_cloud").and_then(|x| x.as_bool());
                let status = v.get("cloud_status").cloned();
                let dps: std::collections::HashMap<String, Value> = v
                    .get("cloud_dps")
                    .and_then(|x| serde_json::from_value(x.clone()).ok())
                    .unwrap_or_default();
                let errors: Vec<DeviceError> = v
                    .get("errors")
                    .and_then(|x| serde_json::from_value(x.clone()).ok())
                    .unwrap_or_default();
                if let Some(dev) = self.cache.devices.iter_mut().find(|d| d.id == pending.device_id) {
                    if let Some(st) = status {
                        dev.cloud_status = Some(st);
                    }
                    if !dps.is_empty() || v.get("cloud_status").is_some() {
                        dev.cloud_dps = dps;
                    }
                    if let Some(o) = online {
                        dev.online_cloud = Some(o);
                    }
                    for e in errors {
                        if !dev.errors.iter().any(|x| x.field == e.field && x.message == e.message) {
                            dev.errors.push(e);
                        }
                    }
                    dev.fetched_at = v.get("fetched_at").and_then(|x| x.as_str()).unwrap_or("").to_string();
                }
                self.cache_dirty = true;
                self.flush_cache_now();
                self.toast(pick(self.lang, "Статус из облака обновлён", "Cloud status refreshed"), ToastKind::Success);
            }
            return;
        }
        // cloud command
        if self.cloud_cmd_req == Some(id) {
            self.cloud_cmd_req = None;
            self.cloud_cmd_view.pending = false;
            match err {
                Some(e) => {
                    let t = i18n::describe_bridge_error(self.lang, &e);
                    self.cloud_cmd_view.error = Some(e);
                    self.cloud_cmd_view.response = None;
                    self.toast(format!("{}: {}", t.title, t.message), ToastKind::Error);
                }
                None => {
                    self.cloud_cmd_view.error = None;
                    self.cloud_cmd_view.response = Some(result.get("response").cloned().unwrap_or(Value::Null));
                    self.toast(pick(self.lang, "Облачная команда отправлена", "Cloud command sent"), ToastKind::Success);
                }
            }
            return;
        }
        // cloud logs
        if self.logs_req.as_ref().map(|p| p.req_id) == Some(id) {
            let pending = self.logs_req.take().unwrap();
            let mut toast_msg: Option<(String, ToastKind)> = None;
            {
                let view = self.cloud_logs.entry(pending.device_id.clone()).or_default();
                view.days = pending.days;
                view.fetched_at = exports::now_local();
                match err {
                    Some(e) => {
                        let t = i18n::describe_bridge_error(self.lang, &e);
                        view.error = Some(e);
                        toast_msg = Some((format!("{}: {}", t.title, t.message), ToastKind::Error));
                    }
                    None => match parse_result::<CloudLogsResult>(result) {
                        Ok(res) => {
                            view.error = None;
                            let count = res.logs.len();
                            view.logs = res.logs;
                            view.response = res.response;
                            toast_msg = Some((format!("{}: {}", pick(self.lang, "Журнал облака загружен", "Cloud log loaded"), count), ToastKind::Success));
                        }
                        Err(e) => {
                            view.error = Some(e);
                        }
                    },
                }
            }
            if let Some((msg, kind)) = toast_msg {
                self.toast(msg, kind);
            }
            return;
        }
    }

    fn handle_bridge_event(&mut self, value: Value) {
        let event = value.get("event").and_then(|v| v.as_str()).unwrap_or("");
        let req_id = value.get("request_id").and_then(|v| v.as_u64());
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        if let Some((device_id, _token)) = self
            .monitor_req
            .as_ref()
            .filter(|m| Some(m.req_id) == req_id)
            .map(|m| (m.device_id.clone(), m.token.clone()))
        {
            match event {
                "monitor.started" => {
                    let version = data.get("version").and_then(|v| v.as_f64());
                    let address = data.get("address").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let via_gateway = data.get("via_gateway").and_then(|v| v.as_str()).map(|s| s.to_string());
                    let monitor_kind = self
                        .find_device(&device_id)
                        .map(|d| match self.device_kind(d) {
                            DeviceKind::ZigbeeSub => "zigbee",
                            DeviceKind::OtherGatewaySub => "ir_rf",
                            _ => "gateway",
                        })
                        .unwrap_or("gateway");
                    let tried_len = data.get("tried_versions").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(1);
                    let dps: std::collections::HashMap<String, Value> = data
                        .get("dps")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    if let Some(m) = self.monitor_req.as_mut() {
                        m.connected = true;
                        m.version_switched = tried_len > 1;
                    }
                    if tried_len > 1 {
                        if let Some(v) = version {
                            let entry = self.cache.overrides.entry(device_id.clone()).or_default();
                            entry.version = format!("{v:.1}");
                        }
                    }
                    self.cache.lan_missing.remove(&device_id);
                    let now = exports::now_local();
                    let snap = self.cache.local_snapshots.entry(device_id.clone()).or_default();
                    snap.ok = true;
                    snap.at = now;
                    if !address.is_empty() {
                        snap.address = address;
                    }
                    snap.version = version;
                    snap.dev_type = if via_gateway.is_some() { monitor_kind.to_string() } else { "default".to_string() };
                    snap.error = None;
                    for (k, v) in dps {
                        snap.dps.insert(k, v);
                    }
                    self.cache_dirty = true;
                }
                "monitor.dps" => {
                    let mut changes: Vec<MonitorChange> = Vec::new();
                    if let Some(arr) = data.get("changes").and_then(|v| v.as_array()) {
                        let at = data.get("at").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        for c in arr {
                            let dp = c.get("dp").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            if dp.is_empty() {
                                continue;
                            }
                            let old = c.get("old").and_then(|v| if v.is_null() { None } else { Some(v.clone()) });
                            let new = c.get("new").and_then(|v| if v.is_null() { None } else { Some(v.clone()) });
                            changes.push(MonitorChange { at: at.clone(), dp, old, new });
                        }
                    }
                    let index = data.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let dps: std::collections::HashMap<String, Value> = data
                        .get("dps")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    if let Some(m) = self.monitor_req.as_mut() {
                        if index > 0 {
                            m.updates = index;
                        }
                        m.changes.extend(changes);
                        if m.changes.len() > 240 {
                            let drop = m.changes.len() - 240;
                            m.changes.drain(0..drop);
                        }
                    }
                    if !dps.is_empty() {
                        self.cache.lan_missing.remove(&device_id);
                        let now = exports::now_local();
                        let snap = self.cache.local_snapshots.entry(device_id.clone()).or_default();
                        snap.ok = true;
                        snap.at = now;
                        snap.error = None;
                        for (k, v) in dps {
                            snap.dps.insert(k, v);
                        }
                        self.cache_dirty = true;
                    }
                }
                "monitor.retry" => {
                    if let Some(m) = self.monitor_req.as_mut() {
                        m.version_switched = true;
                    }
                }
                _ => {}
            }
            return;
        }
        if self.sync_req.as_ref().map(|s| s.req_id) == req_id {
            let st = self.sync_req.as_mut().unwrap();
            match event {
                "sync.started" => {
                    st.total = data.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    st.index = 0;
                    st.got_first = true;
                }
                "sync.device.progress" => {
                    st.total = data.get("total").and_then(|v| v.as_u64()).map(|v| v as usize).unwrap_or(st.total);
                    st.index = data.get("index").and_then(|v| v.as_u64()).unwrap_or(st.index as u64) as usize;
                    st.current_name = data.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                }
                "sync.device" => {
                    if let Some(dev_val) = data.get("device") {
                        if let Ok(dev) = serde_json::from_value::<DeviceRecord>(dev_val.clone()) {
                            st.total = data.get("total").and_then(|v| v.as_u64()).map(|v| v as usize).unwrap_or(st.total);
                            st.index = data.get("index").and_then(|v| v.as_u64()).unwrap_or(st.index as u64) as usize;
                            st.current_name = dev.name.clone();
                            self.update_device_local(dev);
                            if self.selected_device.is_none() {
                                self.selected_device = self.cache.devices.first().map(|d| d.id.clone());
                            }
                            self.cache_dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_ping_result(&mut self, ctx: &egui::Context, ok: bool, result: Value, err: Option<BridgeErrorPayload>) {
        self.bridge_starting = false;
        if ok {
            match parse_result::<BridgeInfo>(result) {
                Ok(info) => {
                    log_line(&format!(
                        "bridge ready: tinytuya {} overlay={} python {} bridge {}",
                        info.tinytuya_version, info.tinytuya_overlay, info.python_version, info.bridge_version
                    ));
                    self.bridge_ready = true;
                    self.bridge_error = None;
                    self.bridge_info = Some(info.clone());
                    self.overlay_meta = update::overlay_meta(&self.paths);
                    if let Some(expected) = self.pending_ping_after_install.take() {
                        if update::normalize_version(&info.tinytuya_version) == update::normalize_version(&expected) {
                            self.tinytuya_update = None;
                            self.toast(format!("tinytuya {} {}", expected, pick(self.lang, "активна", "is active")), ToastKind::Success);
                        } else {
                            self.tinytuya_install_error = Some(format!(
                                "{}: expected {expected}, got {}",
                                pick(self.lang, "Версия tinytuya после перезапуска не совпала", "tinytuya version mismatch after restart"),
                                info.tinytuya_version
                            ));
                        }
                    }
                    self.maybe_after_bridge_ready(ctx);
                }
                Err(e) => {
                    self.bridge_ready = false;
                    self.bridge_error = Some(e.message);
                }
            }
        } else {
            let e = err.unwrap_or(BridgeErrorPayload { code: "ping".into(), message: "Bridge did not respond".into(), hint: None, details: None, traceback: None });
            let import_failed = e.code == "tinytuya_import" || e.message.to_ascii_lowercase().contains("tinytuya") || e.code == "bridge_exception";
            let overlay_dir = self.paths.pylib_dir().join("tinytuya");
            if import_failed && overlay_dir.exists() && !self.overlay_rollback_tried {
                // Broken overlay after a library update: quarantine it and retry with the bundled version.
                self.overlay_rollback_tried = true;
                let failed = self.paths.pylib_dir().join(format!("tinytuya.failed-{}", update::now_secs()));
                log_line(&format!("tinytuya overlay failed to import ({}); moving {} to {}", e.message, overlay_dir.display(), failed.display()));
                let _ = std::fs::remove_dir_all(&failed);
                let moved = std::fs::rename(&overlay_dir, &failed).is_ok();
                let _ = std::fs::remove_file(self.paths.pylib_dir().join("overlay.json"));
                if moved {
                    self.overlay_meta = None;
                    self.toast(
                        pick(self.lang, "Обновление tinytuya повреждено — выполнен откат на встроенную версию", "The tinytuya update is broken — rolled back to the bundled version"),
                        ToastKind::Error,
                    );
                    self.restart_bridge();
                    return;
                }
            }
            self.bridge_ready = false;
            self.bridge_error = Some(format!("{}: {}", e.message, i18n::cloud_error_hint(self.lang, e.hint.as_deref()).unwrap_or_default()));
            log_line(&format!("ping failed: code={} message={}", e.code, e.message));
        }
    }

    pub fn maybe_after_bridge_ready(&mut self, _ctx: &egui::Context) {
        if !self.bridge_ready {
            return;
        }
        if !self.startup_sync_requested {
            self.startup_sync_requested = true;
            if !self.demo_mode && self.has_credentials() && self.cache.devices.is_empty() && self.sync_req.is_none() {
                self.start_sync(true);
            }
        }
        if !self.auto_checked_once {
            self.auto_checked_once = true;
            let now = self.now_secs();
            if self.settings.auto_check_tinytuya && now - self.settings.last_tinytuya_check > 12 * 3600 {
                self.start_update_check(true);
            }
            if self.settings.auto_check_app && update::app_update_configured() && !self.app_auto_checked {
                self.app_auto_checked = true;
                self.start_app_check(true);
            }
        }
    }

    fn handle_sync_result(&mut self, _ctx: &egui::Context, ok: bool, result: Value, err: Option<BridgeErrorPayload>) {
        self.sync_req = None;
        if !ok {
            let e = err.unwrap_or(BridgeErrorPayload { code: "sync".into(), message: "Cloud sync failed".into(), hint: None, details: None, traceback: None });
            log_line(&format!("cloud sync failed: code={} message={}", e.code, e.message));
            if self.settings_open {
                self.form_error = Some(e);
            } else {
                self.sync_error = Some(e);
            }
            self.toast(pick(self.lang, "Не удалось синхронизировать данные с облаком", "Cloud sync failed"), ToastKind::Error);
            return;
        }
        match parse_result::<CloudSyncResult>(result) {
            Ok(res) => {
                let count = res.devices.len();
                self.cache.devices = res.devices;
                self.cache.fetched_at = res.fetched_at;
                self.cache.raw_getdevices = Some(res.raw);
                if let Some(c) = &self.settings.credentials {
                    self.cache.region = c.region.clone();
                }
                if res.duration_ms > 0 {
                    log_line(&format!("cloud sync done: {count} devices in {} ms", res.duration_ms));
                }
                self.cache.version = 1;
                self.cache_dirty = true;
                self.flush_cache_now();
                self.sync_error = None;
                self.clear_form_errors();
                if self.selected_device.as_ref().and_then(|id| self.find_device(id)).is_none() {
                    self.selected_device = self.cache.devices.first().map(|d| d.id.clone());
                }
                self.raw_key.clear();
                self.settings_open = false;
                let msg = format!("{}: {}", pick(self.lang, "Синхронизация завершена, устройств", "Sync complete, devices"), count);
                self.toast(msg, ToastKind::Success);
            }
            Err(e) => {
                self.sync_error = Some(e.clone());
                self.toast(e.message, ToastKind::Error);
            }
        }
    }

    pub fn handle_update_event(&mut self, ctx: &egui::Context, ev: UpdateEvent) {
        match ev {
            UpdateEvent::TinytuyaChecked(res) => {
                let was_auto = self.tinytuya_check_auto;
                self.tinytuya_checking = false;
                self.auto_check_in_progress = false;
                self.settings.last_tinytuya_check = self.now_secs();
                self.save_settings_now();
                match res {
                    Ok(info) => {
                        let newer = info.newer;
                        let latest = info.latest.clone();
                        let should_auto_install = was_auto && newer && self.settings.auto_install_tinytuya;
                        self.tinytuya_update = Some(info);
                        self.tinytuya_check_error = None;
                        if should_auto_install {
                            self.toast(format!("tinytuya {latest}: {}", pick(self.lang, "найдено обновление, устанавливаю…", "update found, installing…")), ToastKind::Info);
                            self.start_update_install();
                        } else if newer {
                            if !was_auto {
                                self.toast(format!("tinytuya {latest}: {}", pick(self.lang, "доступно обновление", "update available")), ToastKind::Info);
                            }
                        } else if !was_auto {
                            self.toast(format!("tinytuya {} — {}", self.tinytuya_version(), pick(self.lang, "последняя версия", "latest version")), ToastKind::Success);
                        }
                    }
                    Err(e) => {
                        self.tinytuya_check_error = Some(e);
                        if !was_auto {
                            self.toast(pick(self.lang, "Не удалось проверить обновления tinytuya", "Failed to check tinytuya updates"), ToastKind::Error);
                        }
                    }
                }
            }
            UpdateEvent::TinytuyaInstallDone(res) => {
                self.tinytuya_installing = false;
                match res {
                    Ok(version) => {
                        log_line(&format!("tinytuya update installed, verifying via bridge restart: {version}"));
                        self.tinytuya_install_error = None;
                        self.overlay_rollback_tried = false;
                        self.overlay_meta = update::overlay_meta(&self.paths);
                        self.pending_ping_after_install = Some(version);
                        self.restart_bridge();
                    }
                    Err(e) => {
                        log_line(&format!("tinytuya update failed: {e}"));
                        self.tinytuya_install_error = Some(e.clone());
                        self.toast(format!("tinytuya: {e}"), ToastKind::Error);
                    }
                }
            }
            UpdateEvent::AppChecked(res) => {
                self.app_checking = false;
                match res {
                    Ok(info) => {
                        let newer = info.newer;
                        let configured = info.configured;
                        self.app_update = Some(info);
                        self.app_check_error = None;
                        if configured && newer {
                            self.toast(pick(self.lang, "Доступно обновление приложения", "An app update is available"), ToastKind::Info);
                        }
                    }
                    Err(e) => {
                        self.app_check_error = Some(e);
                    }
                }
            }
            UpdateEvent::AppStaged(res) => {
                self.app_installing = false;
                match res {
                    Ok(()) => {
                        self.toast(
                            pick(self.lang, "Обновление загружено. Приложение закроется для установки…", "Update downloaded. The app will close to install it…"),
                            ToastKind::Info,
                        );
                        self.app_exit_pending = true;
                    }
                    Err(e) => {
                        self.app_install_error = Some(e.clone());
                        self.toast(format!("{}: {e}", pick(self.lang, "Ошибка обновления приложения", "App update failed")), ToastKind::Error);
                    }
                }
            }
        }
        let _ = ctx;
    }

    /// Drain all background events. Called once per frame.
    pub fn process_ui_events(&mut self, ctx: &egui::Context) {
        let events: Vec<UiEvent> = self.ui_rx.try_iter().collect();
        for ev in events {
            match ev {
                UiEvent::Bridge(value) => self.handle_bridge_message(ctx, value),
                UiEvent::BridgeStarted(generation) => {
                    self.bridge_gen = generation;
                    log_line(&format!("bridge process started (generation {generation})"));
                }
                UiEvent::BridgeExited { generation, reason } => {
                    if generation == self.bridge_gen && self.bridge_ready {
                        log_line(&format!("bridge process exited unexpectedly: {reason}"));
                        self.bridge_ready = false;
                        self.toast(pick(self.lang, "Мост tinytuya завершился — перезапуск…", "tinytuya bridge exited — restarting…"), ToastKind::Error);
                        self.restart_bridge();
                    } else if generation == self.bridge_gen && !self.bridge_ready && self.bridge_starting && self.bridge_error.is_none() {
                        // process exited before ping; show diagnostics
                        self.bridge_starting = false;
                        let tail = self.bridge_stderr_tail.iter().rev().take(4).cloned().collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
                        self.bridge_error = Some(if tail.is_empty() { format!("Bridge exited before startup ({reason})") } else { format!("Bridge exited before startup: {tail}") });
                    }
                }
                UiEvent::BridgeStderr(line) => {
                    if self.bridge_stderr_tail.len() >= 60 {
                        self.bridge_stderr_tail.pop_front();
                    }
                    self.bridge_stderr_tail.push_back(line);
                }
                UiEvent::BridgeLaunchError(e) => {
                    log_line(&format!("bridge launch error: {e}"));
                    self.bridge_error = Some(e.clone());
                    self.bridge_starting = false;
                    if self.bridge_ready {
                        self.bridge_ready = false;
                        self.toast(format!("{}: {e}", pick(self.lang, "Ошибка моста tinytuya", "tinytuya bridge error")), ToastKind::Error);
                    }
                }
                UiEvent::Update(ev) => self.handle_update_event(ctx, ev),
            }
        }
    }

    /// Periodic tasks: cache flushing, update auto-checks, cleanup.
    pub fn periodic_tasks(&mut self, ctx: &egui::Context) {
        self.last_tick = Instant::now();
        if self.cache_dirty && self.last_cache_flush.elapsed() > Duration::from_millis(800) {
            self.flush_cache_now();
        }
        if self.last_auto_check_scan.elapsed() > Duration::from_secs(60) {
            self.last_auto_check_scan = Instant::now();
            if self.bridge_ready && !self.tinytuya_checking && !self.tinytuya_installing && self.settings.auto_check_tinytuya {
                let now = self.now_secs();
                if now - self.settings.last_tinytuya_check > 12 * 3600 {
                    self.start_update_check(true);
                }
            }
        }
        // Expire old toasts every frame.
        self.toasts.retain(|t| t.created.elapsed() < Duration::from_secs(5));
        if self.app_exit_pending {
            self.flush_cache_now();
            self.save_settings_now();
            self.app_exit_pending = false;
            if let Some(b) = &self.bridge {
                b.shutdown();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
