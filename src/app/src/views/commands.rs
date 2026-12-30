//! "Control" tab: local commands, cloud commands and raw multi-DP commands.

use crate::catalog;
use crate::exports;
use crate::i18n::{action_label, describe_bridge_error, local_error_text};
use crate::models::*;
use crate::state::*;
use crate::theme;
use crate::views::dps::value_editor;
use crate::widgets;
use eframe::egui::{self, Align, CornerRadius, Frame, Label, Layout, Margin, RichText, Stroke};
use serde_json::Value;

const VERSIONS: [&str; 5] = ["3.1", "3.2", "3.3", "3.4", "3.5"];

impl App {
    fn parse_manual_value(text: &str) -> Result<Value, String> {
        let t = text.trim();
        if t.is_empty() {
            return Err("Введите значение".into());
        }
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            return Ok(v);
        }
        Ok(Value::String(t.to_string()))
    }

    pub fn view_tab_commands(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let total_w = ui.available_width();
        let two_cols = total_w >= 960.0;
        let col_w = if two_cols { (total_w - 12.0) / 2.0 } else { total_w };
        if two_cols {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(col_w);
                    self.local_command_panel(ui, device, snapshot);
                    ui.add_space(10.0);
                    self.local_result_panel(ui, device, snapshot);
                });
                ui.add_space(12.0);
                ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(col_w);
                    self.cloud_command_panel(ui, device, snapshot);
                    ui.add_space(10.0);
                    self.cloud_command_result_panel(ui);
                });
            });
        } else {
            self.local_command_panel(ui, device, snapshot);
            ui.add_space(10.0);
            self.local_result_panel(ui, device, snapshot);
            ui.add_space(10.0);
            self.cloud_command_panel(ui, device, snapshot);
            ui.add_space(10.0);
            self.cloud_command_result_panel(ui);
        }
    }

    fn local_command_panel(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let pal = self.pal;
        let lang = self.lang;
        let device_id = device.id.clone();
        let any_local_busy = self.local_req.is_some();
        self.ensure_override(&device_id);
        let mut changed = false;
        let via_gw = device.via_gateway();
        let gateway = if via_gw { self.gateway_for(device).cloned() } else { None };
        let mut open_gateway: Option<String> = None;
        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &pal, self.tr("Локальная команда", "Local command"));
            ui.add_space(2.0);
            let child_kind = self.device_kind(device);
            let intro = if via_gw {
                match child_kind {
                    DeviceKind::ZigbeeSub => self.tr(
                        "Zigbee-устройство: команда отправляется через родительский шлюз (его IP, Local Key и версия протокола) с адресацией по CID (node_id). Поддерживаются протоколы 3.1–3.5.",
                        "Zigbee device: the command is routed through the parent gateway (its IP, local key and protocol version) and addressed by CID (node_id). Protocols 3.1–3.5 are supported.",
                    ),
                    _ => self.tr(
                        "Виртуальное устройство IR/RF-шлюза (не Zigbee): команда отправляется через родительский шлюз (его IP, Local Key и версия протокола) с адресацией по CID (node_id). Поддерживаются протоколы 3.1–3.5.",
                        "Virtual device of an IR/RF gateway (not Zigbee): the command is routed through the parent gateway (its IP, local key and protocol version) and addressed by CID (node_id). Protocols 3.1–3.5 are supported.",
                    ),
                }
            } else {
                self.tr(
                    "Команда отправляется напрямую устройству по локальной сети (порт 6668) с Local Key. Поддерживаются протоколы 3.1–3.5.",
                    "The command goes directly to the device over the LAN (port 6668) using the local key. Protocols 3.1–3.5 are supported.",
                )
            };
            ui.add(
                egui::Label::new(RichText::new(intro).color(pal.muted).font(theme::font_regular(12.5))).wrap(),
            );
            ui.add_space(6.0);
            let l_ip = self.tr("IP-адрес", "IP address");
            let l_proto = self.tr("Протокол", "Protocol");
            let l_timeout = self.tr("Таймаут", "Timeout");
            let l_retries = self.tr("Повторы", "Retries");
            let l_adv = self.tr("Дополнительно", "Advanced");
            let l_port = self.tr("Порт", "Port");
            let l_preserve = self.tr("preserve_spaces (пробелы в JSON)", "preserve_spaces (spaces in JSON)");
            let discovered_version = self.cache.discovered.get(&device_id).map(|d| d.version.clone()).unwrap_or_default();
            let auto_ver = if !device.version.trim().is_empty() {
                device.version.trim().to_string()
            } else if !discovered_version.trim().is_empty() {
                discovered_version.trim().to_string()
            } else {
                "3.3".to_string()
            };
            let auto_text = format!("{} ({})", self.tr("авто", "auto"), auto_ver);
            let mut changed_local = false;
            if via_gw {
                // Gateway child: IP and protocol version belong to the gateway.
                match &gateway {
                    Some(gw) => {
                        let gw_name = if gw.name.trim().is_empty() { gw.id.as_str() } else { gw.name.trim() };
                        let gw_ip = self.effective_address(gw);
                        let gw_ver = self.effective_version_for(gw);
                        let cid = device.node_id.trim();
                        let text = match self.lang {
                            crate::i18n::Lang::Ru => format!(
                                "Шлюз «{gw_name}»: IP {}, протокол v{}{}. CID: {}. IP и протокол меняются в карточке шлюза.",
                                if gw_ip.is_empty() { "—" } else { gw_ip.as_str() },
                                gw_ver.trim(),
                                if gw.local_key.trim().is_empty() { " · Local Key не загружен" } else { "" },
                                if cid.is_empty() { "—" } else { cid },
                            ),
                            crate::i18n::Lang::En => format!(
                                "Gateway “{gw_name}”: IP {}, protocol v{}{}. CID: {}. IP and protocol are configured in the gateway card.",
                                if gw_ip.is_empty() { "—" } else { gw_ip.as_str() },
                                gw_ver.trim(),
                                if gw.local_key.trim().is_empty() { " · local key not loaded" } else { "" },
                                if cid.is_empty() { "—" } else { cid },
                            ),
                        };
                        widgets::info_box(ui, &pal, &text);
                        if widgets::ghost_button(ui, &pal, self.tr("Открыть карточку шлюза →", "Open the gateway card →")).clicked() {
                            open_gateway = Some(gw.id.clone());
                        }
                    }
                    None => {
                        let msg = if device.gateway_id.trim().is_empty() {
                            self.tr("Не указан gateway_id — неизвестно, через какой шлюз управлять устройством.", "No gateway_id — the gateway for this device is unknown.").to_string()
                        } else {
                            match self.lang {
                                crate::i18n::Lang::Ru => format!("Шлюз {} не найден в списке устройств. Обновите список из облака.", device.gateway_id.trim()),
                                crate::i18n::Lang::En => format!("Gateway {} is not in the device list. Sync the list from the cloud.", device.gateway_id.trim()),
                            }
                        };
                        widgets::warning_box(ui, &pal, &msg);
                    }
                }
            }
            {
                let ov = self.cache.overrides.get_mut(&device_id).unwrap();
                if !via_gw {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(l_ip).color(pal.muted).font(theme::font_medium(12.0)));
                        changed_local |= widgets::text_input(ui, &mut ov.address, "192.168.1.50", false, ui.available_width() - 4.0).changed();
                    });
                    ui.add_space(2.0);
                }
                ui.horizontal_wrapped(|ui| {
                    if !via_gw {
                        ui.label(RichText::new(l_proto).color(pal.muted).font(theme::font_medium(12.0)));
                        let selected_ver = if ov.version.trim().is_empty() { auto_text.clone() } else { format!("v{}", ov.version.trim()) };
                        egui::ComboBox::from_id_salt("local_version_combo2").selected_text(selected_ver).width(116.0).show_ui(ui, |ui| {
                            if ui.selectable_value(&mut ov.version, String::new(), &auto_text).changed() {
                                changed_local = true;
                            }
                            for v in VERSIONS {
                                if ui.selectable_value(&mut ov.version, v.to_string(), format!("v{v}")).changed() {
                                    changed_local = true;
                                }
                            }
                        });
                        ui.add_space(2.0);
                    }
                    ui.label(RichText::new(l_timeout).color(pal.muted).font(theme::font_medium(12.0)));
                    changed_local |= ui.add(egui::DragValue::new(&mut ov.timeout).range(0.5..=30.0).speed(0.1).fixed_decimals(1).suffix(" s")).changed();
                    ui.add_space(2.0);
                    ui.label(RichText::new(l_retries).color(pal.muted).font(theme::font_medium(12.0)));
                    changed_local |= ui.add(egui::DragValue::new(&mut ov.retries).range(1..=10).speed(0.1)).changed();
                });
                ui.collapsing(l_adv, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if !via_gw {
                            ui.label(RichText::new(l_port).color(pal.muted).font(theme::font_regular(12.0)));
                            changed_local |= ui.add(egui::DragValue::new(&mut ov.port).range(1..=65535).speed(1.0)).changed();
                        }
                        changed_local |= ui
                            .checkbox(&mut ov.preserve_spaces, RichText::new(l_preserve).font(theme::font_regular(12.0)))
                            .changed();
                    });
                });
            }
            if changed_local {
                changed = true;
                self.mark_cache_dirty();
            }
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(6.0);

            let schema = &device.schema;
            let mut send_value: Option<(String, Value, Option<String>)> = None;
            let mut selected_item_opt: Option<SchemaItem> = None;
            if !schema.is_empty() {
                if !schema.iter().any(|i| i.dp == self.cmd_dp) {
                    self.cmd_dp = schema[0].dp.clone();
                    self.cmd_editor.key.clear();
                }
                let selected_item = schema.iter().find(|i| i.dp == self.cmd_dp).cloned();
                selected_item_opt = selected_item.clone();
                ui.label(RichText::new(self.tr("Датапоинт (DP)", "Data point (DP)")).color(pal.muted).font(theme::font_medium(12.0)));
                let selected_text = match &selected_item {
                    Some(it) => {
                        let desc = catalog::code_description(lang, &it.code).map(|s| s.to_string()).unwrap_or_else(|| catalog::humanize_code(&it.code));
                        format!("DP {} · {} — {}", it.dp, it.code, desc)
                    }
                    None => self.cmd_dp.clone(),
                };
                egui::ComboBox::from_id_salt("local_dp_combo2").selected_text(selected_text).width(ui.available_width()).show_ui(ui, |ui| {
                    for it in schema {
                        let desc = catalog::code_description(lang, &it.code).map(|s| s.to_string()).unwrap_or_else(|| catalog::humanize_code(&it.code));
                        let text = format!("DP {} · {} — {} [{}]", it.dp, it.code, desc, catalog::short_type(lang, it));
                        if ui.selectable_value(&mut self.cmd_dp, it.dp.clone(), text).changed() {
                            self.cmd_editor.key.clear();
                        }
                    }
                });
                if let Some(item) = &selected_item {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        widgets::badge(ui, &catalog::short_type(lang, item), pal.accent, pal.accent_soft);
                        widgets::badge(ui, &catalog::access_label(lang, item), pal.muted, pal.card_alt);
                        if !item.is_writable() {
                            widgets::badge(ui, self.tr("не указан как управляемый", "not marked writable"), pal.warning, pal.warning_soft);
                        }
                    });
                    widgets::muted(ui, &pal, &format!("{}: {}", self.tr("Допустимо", "Allowed"), catalog::value_spec_summary(lang, item)));
                    let local_v = exports::local_value(snapshot, item).cloned();
                    let cloud_v = device.cloud_value(item).cloned();
                    let prefill = local_v.clone().or(cloud_v.clone());
                    self.cmd_editor.sync(item, prefill.as_ref());
                    ui.add_space(4.0);
                    value_editor(ui, &pal, lang, &mut self.cmd_editor, item, "local");
                }
            } else {
                ui.label(RichText::new(self.tr("DP (вручную: облачная схема недоступна)", "DP (manual: no cloud schema)")).color(pal.muted).font(theme::font_medium(12.0)));
                widgets::text_input(ui, &mut self.cmd_dp, "1", false, 160.0);
                ui.add_space(4.0);
                ui.label(RichText::new(self.tr("Значение (JSON или строка)", "Value (JSON or string)")).color(pal.muted).font(theme::font_medium(12.0)));
                widgets::text_input(ui, &mut self.cmd_editor.text, "true / 100 / text", false, 260.0);
                if let Some(e) = &self.cmd_editor.error {
                    ui.label(RichText::new(e).color(pal.danger).font(theme::font_regular(12.0)));
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::primary_button(ui, &pal, self.tr("Отправить значение", "Send value"), !any_local_busy).clicked() {
                    if let Some(item) = &selected_item_opt {
                        match self.cmd_editor.parse(item, lang) {
                            Ok(value) => {
                                self.cmd_editor.error = None;
                                send_value = Some((item.dp.clone(), value, item.type_name.clone()));
                            }
                            Err(e) => self.cmd_editor.error = Some(e),
                        }
                    } else {
                        let dp = self.cmd_dp.trim().to_string();
                        if dp.is_empty() {
                            self.cmd_editor.error = Some(self.tr("Укажите номер DP", "Enter the DP number").into());
                        } else {
                            match Self::parse_manual_value(&self.cmd_editor.text) {
                                Ok(value) => {
                                    self.cmd_editor.error = None;
                                    send_value = Some((dp, value, None));
                                }
                                Err(e) => self.cmd_editor.error = Some(e),
                            }
                        }
                    }
                }
                if let Some(item) = &selected_item_opt {
                    if widgets::small_button(ui, &pal, self.tr("Взять текущее", "Use current")).clicked() {
                        let cur = exports::local_value(snapshot, item).or_else(|| device.cloud_value(item)).cloned();
                        self.cmd_editor.load(item, cur.as_ref());
                    }
                }
                if widgets::secondary_button(ui, &pal, self.tr("Запросить статус", "Query status"), !any_local_busy).clicked() {
                    self.start_local_status(&device_id);
                }
                if widgets::secondary_button(ui, &pal, self.tr("Heartbeat", "Heartbeat"), !any_local_busy).clicked() {
                    self.start_local(&device_id, "heartbeat", serde_json::json!({}));
                }
            });
            if let Some((dp, value, t)) = send_value {
                self.start_local_set_value(&device_id, &dp, value, t.as_deref());
            }

            ui.add_space(4.0);
            ui.collapsing(self.tr("Служебные команды", "Service commands"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if widgets::secondary_button(ui, &pal, self.tr("Updatedps (выбранный DP)", "Updatedps (selected DP)"), !any_local_busy).clicked() {
                        let idx = self.cmd_dp.parse::<i64>().unwrap_or(1);
                        self.start_local(&device_id, "updatedps", serde_json::json!({"index": [idx.max(1)]}));
                    }
                    if widgets::secondary_button(ui, &pal, self.tr("Определить доступные DP (медленно)", "Detect available DPs (slow)"), !any_local_busy).clicked() {
                        self.start_local(&device_id, "detect_dps", serde_json::json!({}));
                    }
                    if widgets::ghost_button(ui, &pal, self.tr("Информация о продукте (AP_CONFIG)", "Product info (AP_CONFIG)")).clicked() {
                        self.start_local(&device_id, "product", serde_json::json!({}));
                    }
                });
                if let Some(snap) = snapshot {
                    if !snap.dps.is_empty() {
                        widgets::muted(ui, &pal, &format!("{}: {} {}", self.tr("Известно DP локально", "DPs known locally"), snap.dps.len(), self.tr("(см. вкладку «Датапоинты»)", "(see the Data points tab)")));
                    }
                }
            });

            ui.add_space(4.0);
            ui.collapsing(self.tr("Несколько DP одной командой (JSON)", "Multiple DPs in one command (JSON)"), |ui| {
                widgets::muted(ui, &pal, self.tr("Объект вида {\"1\": true, \"2\": 100} — отправляется через set_multiple_values.", "An object like {\"1\": true, \"2\": 100} sent via set_multiple_values."));
                widgets::code_editor(ui, &pal, &mut self.raw_multi_json, 3, ui.available_width());
                if let Some(e) = &self.raw_multi_error {
                    ui.label(RichText::new(e).color(pal.danger).font(theme::font_regular(12.0)));
                }
                if widgets::secondary_button(ui, &pal, self.tr("Отправить JSON", "Send JSON"), !any_local_busy).clicked() {
                    match serde_json::from_str::<Value>(self.raw_multi_json.trim()) {
                        Ok(Value::Object(map)) if !map.is_empty() => {
                            self.raw_multi_error = None;
                            self.start_local(&device_id, "set_multiple", serde_json::json!({"data": Value::Object(map)}));
                        }
                        Ok(_) => self.raw_multi_error = Some(self.tr("Нужен непустой JSON-объект", "A non-empty JSON object is required").into()),
                        Err(e) => self.raw_multi_error = Some(format!("{}: {e}", self.tr("Некорректный JSON", "Invalid JSON"))),
                    }
                }
            });
        });
        if let Some(gw_id) = open_gateway {
            self.on_device_selected(ui.ctx(), &gw_id);
            self.tab = DeviceTab::Overview;
        }
    }

    fn local_result_panel(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let pal = self.pal;
        let lang = self.lang;
        let Some(res) = self.local_last.get(&device.id).cloned() else {
            widgets::soft_card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::muted(
                    ui,
                    &pal,
                    self.tr("Здесь появится ответ устройства на последнюю локальную команду.", "The device response to the last local command will appear here."),
                );
            });
            return;
        };
        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}: {}", self.tr("Ответ устройства", "Device response"), action_label(lang, &res.action))).color(pal.text).font(theme::font_semibold(15.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if res.ok {
                        widgets::badge(ui, self.tr("Успешно", "Success"), pal.success, pal.success_soft);
                    } else {
                        widgets::badge(ui, self.tr("Ошибка", "Error"), pal.danger, pal.danger_soft);
                    }
                });
            });
            ui.add_space(2.0);
            let eff = &res.effective;
            let mut meta = format!("{}: {} {}", self.tr("Время", "Duration"), res.duration_ms, self.tr("мс", "ms"));
            if !eff.address.is_empty() {
                meta.push_str(&format!(" · {} · {}", eff.address, eff.version.map(|v| format!("v{v:.1}")).unwrap_or_default()));
            }
            if !eff.dev_type.is_empty() && eff.dev_type != "default" {
                let display_type = match eff.dev_type.as_str() {
                    "ir_rf" => "IR/RF",
                    other => other,
                };
                meta.push_str(&format!(" · {display_type}"));
            }
            if let Some(gw) = eff.via_gateway.as_deref().filter(|s| !s.trim().is_empty()) {
                meta.push_str(&format!(" · {} {gw}", self.tr("через шлюз", "via gateway")));
            }
            widgets::muted(ui, &pal, &meta);
            let hidden_here = exports::hidden_dps(device, &exports::result_dps(&res));
            if !hidden_here.is_empty() {
                ui.add_space(4.0);
                let ids: Vec<&str> = hidden_here.iter().map(|(k, _)| k.as_str()).collect();
                let msg = match lang {
                    crate::i18n::Lang::Ru => format!(
                        "В ответе есть DP вне облачной схемы ({}). Это скрытые или сервисные датапоинты — смотрите вкладку «Обмен» и «Датапоинты».",
                        ids.join(", ")
                    ),
                    crate::i18n::Lang::En => format!(
                        "The response contains DPs that are not in the cloud schema ({}). These are hidden or service data points — see the “Exchange” and “Data points” tabs.",
                        ids.join(", ")
                    ),
                };
                widgets::warning_box(ui, &pal, &msg);
            }
            if let Some(err) = &res.error {
                ui.add_space(4.0);
                widgets::error_box(ui, &pal, &local_error_text(lang, err), &err.message, None);
            }
            if res.warning.as_deref() == Some("empty_ack") {
                ui.add_space(4.0);
                widgets::info_box(ui, &pal, self.tr("Устройство подтвердило команду пустым ответом (ACK без данных) — это нормально для многих устройств.", "The device acknowledged the command with an empty payload (ACK without data) — normal for many devices."));
            }
            ui.add_space(6.0);
            match &res.response {
                Some(v) => {
                    let pretty = exports::pretty_json(v);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(self.tr("Ответ (JSON)", "Response (JSON)")).color(pal.muted).font(theme::font_medium(12.5)));
                        widgets::copy_button(ui, &pal, &pretty, self.tr("Копировать ответ", "Copy response"));
                    });
                    code_block(ui, &pal, &pretty, 12);
                }
                None => {
                    widgets::muted(ui, &pal, self.tr("Ответ без полезной нагрузки (пустой ACK).", "No payload in the response (empty ACK)."));
                }
            }
            ui.add_space(6.0);
            crate::views::exchange::compact_exchange(ui, &pal, lang, &res, res.finished_at.as_str(), !res.ok);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::secondary_button(ui, &pal, self.tr("Открыть журнал обмена", "Open exchange log"), true).clicked() {
                    self.tab = DeviceTab::Exchange;
                }
                if widgets::ghost_button(ui, &pal, self.tr("Копировать JSON ответа", "Copy response JSON")).clicked() {
                    let text = res.response.as_ref().map(exports::pretty_json).unwrap_or_default();
                    self.copy_text(ui.ctx(), &text);
                }
            });
            if let Some(snap) = snapshot {
                if !snap.dps.is_empty() && res.action == "status" {
                    ui.add_space(4.0);
                    widgets::muted(ui, &pal, &format!("{}: {} · {}", self.tr("Получено значений DP", "DP values received"), snap.dps.len(), snap.at));
                }
            }
        });
    }

    fn cloud_command_panel(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let pal = self.pal;
        let lang = self.lang;
        let demo = self.demo_mode;
        let has_creds = self.has_credentials();
        let pending = self.cloud_cmd_req.is_some();
        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &pal, self.tr("Облачная команда", "Cloud command"));
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(self.tr(
                        "Отправляет команду через Tuya Cloud по коду DP (например, switch_led). Работает без доступа к локальной сети, если устройство поддерживает облачные команды; расходует квоту API.",
                        "Sends a command through Tuya Cloud by DP code (e.g. switch_led). Works without LAN access if the device supports cloud commands; consumes API quota.",
                    ))
                    .color(pal.muted)
                    .font(theme::font_regular(12.5)),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            if !has_creds && !demo {
                widgets::warning_box(ui, &pal, self.tr("Для облачных команд нужны сохранённые ключи Tuya Cloud.", "Saved Tuya Cloud credentials are required for cloud commands."));
                return;
            }
            let schema = &device.schema;
            if schema.is_empty() {
                widgets::warning_box(ui, &pal, self.tr("Схема DP недоступна, поэтому выбрать код для облачной команды нельзя. Обновите устройство из облака.", "The DP schema is unavailable, so there is no code to pick for a cloud command. Refresh the device from the cloud."));
                return;
            }
            if !schema.iter().any(|i| i.code == self.cloud_dp) {
                self.cloud_dp = schema[0].code.clone();
                self.cloud_editor.key.clear();
            }
            let selected_item = schema.iter().find(|i| i.code == self.cloud_dp).cloned();
            ui.label(RichText::new(self.tr("Код DP (code)", "DP code")).color(pal.muted).font(theme::font_medium(12.0)));
            let selected_text = match &selected_item {
                Some(it) => {
                    let desc = catalog::code_description(lang, &it.code).map(|s| s.to_string()).unwrap_or_else(|| catalog::humanize_code(&it.code));
                    format!("{} (DP {}) — {}", it.code, it.dp, desc)
                }
                None => self.cloud_dp.clone(),
            };
            egui::ComboBox::from_id_salt("cloud_dp_combo").selected_text(selected_text).width(ui.available_width()).show_ui(ui, |ui| {
                for it in schema {
                    let desc = catalog::code_description(lang, &it.code).map(|s| s.to_string()).unwrap_or_else(|| catalog::humanize_code(&it.code));
                    let text = format!("{} (DP {}) — {} [{}]", it.code, it.dp, desc, catalog::short_type(lang, it));
                    if ui.selectable_value(&mut self.cloud_dp, it.code.clone(), text).changed() {
                        self.cloud_editor.key.clear();
                    }
                }
            });
            if let Some(item) = &selected_item {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    widgets::badge(ui, &catalog::short_type(lang, item), pal.accent, pal.accent_soft);
                    if !item.in_functions {
                        widgets::badge(ui, self.tr("нет в functions", "not in functions"), pal.warning, pal.warning_soft);
                    }
                });
                widgets::muted(ui, &pal, &format!("{}: {}", self.tr("Допустимо", "Allowed"), catalog::value_spec_summary(lang, item)));
                let prefill = exports::local_value(snapshot, item).or_else(|| device.cloud_value(item)).cloned();
                self.cloud_editor.sync(item, prefill.as_ref());
                ui.add_space(4.0);
                value_editor(ui, &pal, lang, &mut self.cloud_editor, item, "cloud");
            }
            ui.add_space(6.0);
            let mut send: Option<Value> = None;
            ui.horizontal_wrapped(|ui| {
                if widgets::primary_button(ui, &pal, self.tr("Отправить через облако", "Send via cloud"), !pending && (has_creds || demo)).clicked() {
                    if let Some(item) = &selected_item {
                        match self.cloud_editor.parse(item, lang) {
                            Ok(v) => {
                                self.cloud_editor.error = None;
                                send = Some(v);
                            }
                            Err(e) => self.cloud_editor.error = Some(e),
                        }
                    }
                }
                if let Some(item) = &selected_item {
                    if widgets::small_button(ui, &pal, self.tr("Взять текущее", "Use current")).clicked() {
                        let cur = exports::local_value(snapshot, item).or_else(|| device.cloud_value(item)).cloned();
                        self.cloud_editor.load(item, cur.as_ref());
                    }
                }
                if pending {
                    ui.add(egui::Spinner::new().size(14.0).color(pal.accent));
                }
            });
            if let Some(value) = send {
                if let Some(item) = &selected_item {
                    self.start_cloud_command(&device.id, &item.code, value);
                }
            }
            ui.add_space(4.0);
            widgets::muted(
                ui,
                &pal,
                self.tr(
                    "Подсказка: для значений Integer в облаке обычно используется то же целое число, что и в протоколе (без учёта scale).",
                    "Tip: cloud Integer values normally use the same raw integer as the protocol (before scale is applied).",
                ),
            );
        });
    }

    fn cloud_command_result_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let view = self.cloud_cmd_view.clone();
        if view.pending {
            widgets::soft_card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::busy_line(ui, &pal, self.tr("Отправка облачной команды…", "Sending the cloud command…"));
            });
            return;
        }
        if let Some(err) = &view.error {
            let t = describe_bridge_error(self.lang, err);
            widgets::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_title(ui, &pal, self.tr("Ответ облака", "Cloud response"));
                ui.add_space(4.0);
                if let Some(sent) = &view.sent {
                    widgets::muted(ui, &pal, &format!("{}: {}", self.tr("Отправлено", "Sent"), serde_json::to_string(sent).unwrap_or_default()));
                }
                ui.add_space(4.0);
                widgets::error_box(ui, &pal, &t.title, &t.message, t.hint.as_deref());
                if let Some(details) = &err.details {
                    ui.add_space(4.0);
                    ui.collapsing(self.tr("Подробности ответа", "Response details"), |ui| {
                        code_block(ui, &pal, &exports::pretty_json(details), 8);
                    });
                }
            });
            return;
        }
        if let Some(resp) = &view.response {
            widgets::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.tr("Ответ облака", "Cloud response")).color(pal.text).font(theme::font_semibold(15.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        widgets::badge(ui, self.tr("Успешно", "Success"), pal.success, pal.success_soft);
                    });
                });
                ui.add_space(4.0);
                if let Some(sent) = &view.sent {
                    let s = serde_json::to_string(sent).unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("{}: ", self.tr("Отправлено", "Sent"))).color(pal.muted).font(theme::font_regular(12.0)));
                        ui.add(Label::new(RichText::new(s).color(pal.text).font(theme::font_mono(11.5))).wrap());
                    });
                }
                let pretty = exports::pretty_json(resp);
                ui.horizontal(|ui| {
                    widgets::copy_button(ui, &pal, &pretty, self.tr("Копировать ответ", "Copy response"));
                });
                code_block(ui, &pal, &pretty, 8);
            });
        }
    }
}

pub fn code_block(ui: &mut egui::Ui, pal: &crate::theme::Palette, text: &str, rows: usize) {
    Frame::new()
        .fill(pal.code_bg)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut display = text.to_string();
            ui.add(
                egui::TextEdit::multiline(&mut display)
                    .font(theme::font_mono(12.0))
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .frame(false)
                    .interactive(false),
            );
        });
}
