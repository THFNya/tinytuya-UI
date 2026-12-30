//! "Cloud" tab: online status, cloud DP snapshot and cloud activity logs.

use crate::catalog;
use crate::exports;
use crate::i18n::describe_bridge_error;
use crate::models::*;
use crate::state::*;
use crate::theme;
use crate::views::commands::code_block;
use crate::views::format_iso;
use crate::widgets;
use chrono::{DateTime, Local};
use eframe::egui::{self, Align, Label, Layout, RichText};
use serde_json::Value;

impl App {
    pub fn view_tab_cloud(&mut self, ui: &mut egui::Ui, device: &DeviceRecord) {
        let pal = self.pal;
        let lang = self.lang;
        let device_id = device.id.clone();
        let status_pending = self.cloud_status_req.as_ref().map(|p| p.device_id == device_id).unwrap_or(false);
        let logs_pending = self.logs_req.as_ref().map(|p| p.device_id == device_id).unwrap_or(false);
        let any_logs_pending = self.logs_req.is_some();
        let any_status_pending = self.cloud_status_req.is_some();

        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                widgets::section_title(ui, &pal, self.tr("Состояние в облаке Tuya", "State in Tuya Cloud"));
                match device.online_cloud {
                    Some(true) => {
                        widgets::badge(ui, self.tr("В сети", "Online"), pal.success, pal.success_soft);
                    }
                    Some(false) => {
                        widgets::badge(ui, self.tr("Не в сети", "Offline"), pal.muted, pal.card_alt);
                    }
                    None => {
                        widgets::badge(ui, self.tr("Неизвестно", "Unknown"), pal.warning, pal.warning_soft);
                    }
                }
            });
            ui.add_space(2.0);
            widgets::muted(
                ui,
                &pal,
                &format!(
                    "{}: {} · {}: {}",
                    self.tr("Данные устройства получены", "Device data fetched"),
                    format_iso(&device.fetched_at),
                    self.tr("значений в облачном статусе", "values in cloud status"),
                    device.cloud_dps.len()
                ),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::primary_button(ui, &pal, self.tr("Обновить статус из облака", "Refresh cloud status"), self.has_credentials() && !self.demo_mode && !any_status_pending).clicked() {
                    self.start_cloud_status(&device_id);
                }
                if status_pending {
                    ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                    widgets::muted(ui, &pal, self.tr("Запрос getstatus / getconnectstatus…", "Calling getstatus / getconnectstatus…"));
                }
                if !self.has_credentials() && !self.demo_mode {
                    widgets::muted(ui, &pal, self.tr("Нужны ключи облака", "Cloud credentials required"));
                }
            });
            ui.add_space(6.0);

            if device.cloud_dps.is_empty() {
                widgets::muted(
                    ui,
                    &pal,
                    self.tr(
                        "Облачный статус пуст или ещё не загружался. Нажмите «Обновить статус из облака» (getstatus). Устройства Zigbee и некоторые Wi-Fi устройства могут не отдавать статус через облако.",
                        "The cloud status is empty or has not been loaded. Click “Refresh cloud status” (getstatus). Zigbee devices and some Wi-Fi devices may not report status via the cloud.",
                    ),
                );
            } else {
                let mut entries: Vec<(&String, &Value)> = device.cloud_dps.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                let code_w = 220.0;
                let desc_w = 190.0;
                let val_w = 200.0;
                let copy_w = 96.0;
                egui::Grid::new("cloud_dps_grid").num_columns(4).spacing([10.0, 5.0]).striped(false).show(ui, |ui| {
                    let header = |ui: &mut egui::Ui, w: f32, text: &str| {
                        widgets::cell_label(ui, w, 20.0, RichText::new(text).color(pal.faint).font(theme::font_medium(11.5)));
                    };
                    header(ui, code_w, self.tr("Код DP", "DP code"));
                    header(ui, desc_w, self.tr("Описание", "Description"));
                    header(ui, val_w, self.tr("Значение", "Value"));
                    header(ui, copy_w, "");
                    ui.end_row();
                    for (code, value) in entries {
                        widgets::cell_label(ui, code_w, 20.0, RichText::new(code).color(pal.text).font(theme::font_mono(12.0)));
                        let desc = catalog::code_description(lang, code).map(|s| s.to_string()).unwrap_or_else(|| "—".into());
                        widgets::cell_label(ui, desc_w, 20.0, RichText::new(desc).color(pal.muted).font(theme::font_regular(12.5)));
                        let text = match value {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            widgets::cell_label(ui, val_w, 20.0, RichText::new(text).color(pal.text).font(theme::font_mono(12.5)));
                            let raw = serde_json::to_string(value).unwrap_or_default();
                            widgets::copy_button(ui, &pal, &raw, self.tr("Копировать", "Copy"));
                        });
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                if let Some(st) = &device.cloud_status {
                    let pretty = exports::pretty_json(st);
                    ui.horizontal(|ui| {
                        widgets::copy_button(ui, &pal, &pretty, self.tr("Копировать сырой JSON статуса", "Copy raw status JSON"));
                    });
                }
            }
        });

        ui.add_space(10.0);

        // --- Cloud logs ---
        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                widgets::section_title(ui, &pal, self.tr("Журнал событий облака", "Cloud activity log"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let one_day = self.tr("1 день", "1 day").to_string();
                    let days_unit = self.tr("дн.", "days").to_string();
                    let days_text = format!("{}: {}", self.tr("Период", "Period"), if self.logs_days == 1 { one_day.clone() } else { format!("{} {}", self.logs_days, days_unit) });
                    egui::ComboBox::from_id_salt("logs_days_combo").selected_text(days_text).width(120.0).show_ui(ui, |ui| {
                        for d in [1u32, 3, 7] {
                            let label = if d == 1 { one_day.clone() } else { format!("{d} {days_unit}") };
                            ui.selectable_value(&mut self.logs_days, d, label);
                        }
                    });
                    let can_load = (self.has_credentials() || self.demo_mode) && !any_logs_pending;
                    if widgets::primary_button(ui, &pal, self.tr("Загрузить журнал", "Load log"), can_load).clicked() {
                        self.start_cloud_logs(&device_id, self.logs_days);
                    }
                });
            });
            widgets::muted(
                ui,
                &pal,
                self.tr(
                    "События берутся из getdevicelog (по умолчанию за последние сутки, до 100 записей). Облако отдаёт только события официальных DP — это ограничение Tuya.",
                    "Events come from getdevicelog (last 24 hours by default, up to 100 entries). The cloud only returns events for official DPs — a Tuya limitation.",
                ),
            );
            ui.add_space(4.0);
            if logs_pending {
                widgets::busy_line(ui, &pal, self.tr("Загрузка журнала из облака…", "Loading the cloud log…"));
            }
            if let Some(view) = self.cloud_logs.get(&device_id).cloned() {
                if let Some(err) = &view.error {
                    let t = describe_bridge_error(lang, err);
                    widgets::error_box(ui, &pal, &t.title, &t.message, t.hint.as_deref());
                }
                if !view.logs.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        widgets::muted(ui, &pal, &format!("{}: {} · {} · {}", self.tr("Загружено", "Loaded"), view.logs.len(), view.days, self.tr("дн.", "days")));
                        if let Some(at) = view.fetched_at.strip_suffix("") {
                            widgets::muted(ui, &pal, &format!("· {at}"));
                        }
                        widgets::copy_button(ui, &pal, &exports::cloud_logs_text(lang, device, &view.logs), self.tr("Копировать TXT", "Copy TXT"));
                        if let Some(resp) = &view.response {
                            widgets::copy_button(ui, &pal, &exports::pretty_json(resp), self.tr("Копировать JSON", "Copy JSON"));
                        }
                        if widgets::small_button(ui, &pal, self.tr("Сохранить TXT", "Save TXT")).clicked() {
                            let text = exports::cloud_logs_text(lang, device, &view.logs);
                            let name = format!("cloud-log-{}.txt", crate::views::safe_file_stem(&device.name, &device.id));
                            self.save_with_dialog(&name, self.tr("Текстовый файл", "Text file"), "txt", &text);
                        }
                    });
                    ui.add_space(4.0);
                    egui::Grid::new("cloud_logs_grid").num_columns(3).spacing([12.0, 5.0]).show(ui, |ui| {
                        ui.label(RichText::new(self.tr("Время", "Time")).color(pal.faint).font(theme::font_medium(11.5)));
                        ui.label(RichText::new(self.tr("Тип", "Type")).color(pal.faint).font(theme::font_medium(11.5)));
                        ui.label(RichText::new(self.tr("Данные события", "Event data")).color(pal.faint).font(theme::font_medium(11.5)));
                        ui.end_row();
                        for log in view.logs.iter().take(100) {
                            let ts = log.get("event_time").and_then(|v| v.as_i64()).unwrap_or(0);
                            let time = DateTime::from_timestamp_millis(ts).map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_else(|| ts.to_string());
                            let ev = log.get("event_type").map(|v| match v {
                                Value::Number(n) => n.to_string(),
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            }).unwrap_or_default();
                            let ev_label = match ev.as_str() {
                                "1" => self.tr("онлайн", "online").to_string(),
                                "2" => self.tr("офлайн", "offline").to_string(),
                                "7" => self.tr("DP report", "DP report").to_string(),
                                other => other.to_string(),
                            };
                            let data_raw = log.get("event_data").map(|v| match v {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            }).unwrap_or_default();
                            let data_pretty = serde_json::from_str::<Value>(&data_raw).map(|v| serde_json::to_string(&v).unwrap_or(data_raw.clone())).unwrap_or(data_raw.clone());
                            let desc = serde_json::from_str::<Value>(&data_raw).ok().and_then(|v| v.get("code").and_then(|c| c.as_str()).and_then(|c| catalog::code_description(lang, c)).map(|s| s.to_string()));
                            ui.label(RichText::new(time).color(pal.muted).font(theme::font_mono(11.5)));
                            ui.label(RichText::new(ev_label).color(pal.text).font(theme::font_regular(12.0)));
                            ui.vertical(|ui| {
                                ui.add(Label::new(RichText::new(&data_pretty).color(pal.text).font(theme::font_mono(12.0))).wrap());
                                if let Some(d) = desc {
                                    ui.label(RichText::new(d).color(pal.muted).font(theme::font_regular(11.5)));
                                }
                            });
                            ui.end_row();
                        }
                    });
                } else if view.error.is_none() && !logs_pending {
                    ui.add_space(4.0);
                    widgets::muted(ui, &pal, self.tr("За выбранный период событий нет.", "No events for the selected period."));
                }
                if let Some(resp) = &view.response {
                    ui.add_space(4.0);
                    ui.collapsing(self.tr("Сырой ответ getdevicelog", "Raw getdevicelog response"), |ui| {
                        code_block(ui, &pal, &exports::pretty_json(resp), 10);
                    });
                }
            } else if !logs_pending {
                widgets::muted(ui, &pal, self.tr("Журнал ещё не загружался.", "The log has not been loaded yet."));
            }
        });
    }
}
