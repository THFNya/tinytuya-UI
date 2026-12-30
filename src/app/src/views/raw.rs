//! "JSON" tab: raw cloud documents, mapping and the full export.

use crate::exports;
use crate::models::*;
use crate::state::*;
use crate::widgets;
use eframe::egui::{self, CornerRadius, Frame, Label, Margin, RichText, TextWrapMode};
use serde_json::Value;

impl App {
    fn raw_document(&self, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>, doc: RawDoc) -> Option<String> {
        let missing = |en: &str| None::<String>.or(Some(en.to_string()));
        match doc {
            RawDoc::Normalized => Some(exports::device_export_json(device, snapshot, crate::update::APP_CURRENT_VERSION)),
            RawDoc::RawDevice => device.raw_device.as_ref().map(exports::pretty_json),
            RawDoc::Spec => device.spec.as_ref().map(exports::pretty_json),
            RawDoc::Functions => device.functions.as_ref().map(exports::pretty_json),
            RawDoc::Properties => device.properties.as_ref().map(exports::pretty_json),
            RawDoc::Status => device.cloud_status.as_ref().map(exports::pretty_json),
            RawDoc::Mapping => {
                if matches!(&device.raw_schema, Value::Null) || device.raw_schema.as_object().map(|o| o.is_empty()).unwrap_or(true) {
                    missing("")
                } else {
                    Some(exports::pretty_json(&device.raw_schema))
                }
            }
            RawDoc::Export => Some(exports::device_export_json(device, snapshot, crate::update::APP_CURRENT_VERSION)),
        }
    }

    pub fn view_tab_raw(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let pal = self.pal;
        let docs = [
            (RawDoc::Normalized, self.tr("Устройство (полное)", "Device (full)"), self.tr("Нормализованная карточка устройства вместе с локальными данными и сырыми ответами.", "Normalized device card including local state and raw responses.")),
            (RawDoc::RawDevice, self.tr("Сырое устройство", "Raw device"), self.tr("Запись устройства из ответа облака (local_key, ip, online, время активности и т. д.).", "Device entry from the cloud response (local_key, ip, online, timestamps, etc.).")),
            (RawDoc::Spec, self.tr("Схема (getdps)", "Schema (getdps)"), self.tr("Полный ответ /v1.1/devices/{id}/specifications: status, functions, category.", "Full /v1.1/devices/{id}/specifications response: status, functions, category.")),
            (RawDoc::Functions, self.tr("Функции (getfunctions)", "Functions (getfunctions)"), self.tr("Команды устройства из iot-03/devices/{id}/functions.", "Device commands from iot-03/devices/{id}/functions.")),
            (RawDoc::Properties, self.tr("Свойства (getproperties)", "Properties (getproperties)"), self.tr("Спецификация iot-03/devices/{id}/specification.", "Specification from iot-03/devices/{id}/specification.")),
            (RawDoc::Status, self.tr("Статус (getstatus)", "Status (getstatus)"), self.tr("Облачный снимок значений DP (iot-03/devices/{id}/status).", "Cloud snapshot of DP values (iot-03/devices/{id}/status).")),
            (RawDoc::Mapping, self.tr("Mapping", "Mapping"), self.tr("Таблица соответствия «код → DP → тип → values», как в tinytuya Cloud.getmapping().", "The code → DP → type → values table, as built by tinytuya Cloud.getmapping().")),
        ];
        ui.horizontal_wrapped(|ui| {
            for (doc, label, _hint) in docs.iter() {
                if widgets::tab_button(ui, &pal, label, self.raw_doc == *doc).clicked() {
                    self.raw_doc = *doc;
                }
            }
        });
        let hint = docs.iter().find(|(d, _, _)| *d == self.raw_doc).map(|(_, _, h)| *h).unwrap_or("");
        widgets::muted(ui, &pal, hint);
        ui.add_space(4.0);

        let key = format!("{}|{:?}|{}|{}", device.id, self.raw_doc, device.fetched_at, snapshot.map(|s| s.at.as_str()).unwrap_or(""));
        if self.raw_key != key {
            self.raw_key = key;
            self.raw_text = match self.raw_document(device, snapshot, self.raw_doc) {
                Some(t) => t,
                None => String::new(),
            };
        }
        if self.raw_text.is_empty() {
            widgets::warning_box(ui, &pal, self.tr("Этот документ отсутствует: облако не вернуло его при последней синхронизации, либо поле не заполнено. Попробуйте «Обновить из облака».", "This document is missing: the cloud did not return it during the last sync, or the field is empty. Try “Refresh from cloud”."));
            return;
        }
        let filename = format!(
            "{}-{}.json",
            crate::views::safe_file_stem(&device.name, &device.id),
            match self.raw_doc {
                RawDoc::Normalized => "device",
                RawDoc::RawDevice => "raw-device",
                RawDoc::Spec => "getdps",
                RawDoc::Functions => "getfunctions",
                RawDoc::Properties => "getproperties",
                RawDoc::Status => "getstatus",
                RawDoc::Mapping => "mapping",
                RawDoc::Export => "export",
            }
        );
        ui.horizontal_wrapped(|ui| {
            if widgets::secondary_button(ui, &pal, self.tr("Копировать JSON", "Copy JSON"), true).clicked() {
                let text = self.raw_text.clone();
                self.copy_text(ui.ctx(), &text);
            }
            if widgets::secondary_button(ui, &pal, self.tr("Сохранить JSON", "Save JSON"), true).clicked() {
                let text = self.raw_text.clone();
                self.save_with_dialog(&filename, "JSON", "json", &text);
            }
            widgets::muted(ui, &pal, &format!("{}: {} {}", self.tr("Размер", "Size"), self.raw_text.len(), self.tr("байт", "bytes")));
        });
        ui.add_space(6.0);
        Frame::new()
            .fill(pal.code_bg)
            .stroke(egui::Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::both()
                    .id_salt(("raw_json_scroll", device.id.as_str(), self.raw_doc as u8))
                    .max_height(560.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(Label::new(RichText::new(&self.raw_text).color(pal.text).font(crate::theme::font_mono(12.0))).selectable(true).wrap_mode(TextWrapMode::Extend));
                    });
            });
    }
}
