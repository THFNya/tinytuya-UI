//! "Data points" tab: searchable DP table, decoded details and quick commands.

use crate::catalog;
use crate::exports;
use crate::i18n::{pick, Lang};
use crate::models::*;
use crate::state::*;
use crate::theme::{self, Palette};
use crate::widgets;
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Label, Layout, Margin, RichText, Sense, Stroke, Ui, UiBuilder};

/// Type-aware value editor shared by the DP details, local and cloud command panels.
///
/// `scope` must be unique per editor instance rendered in the same frame
/// ("dp", "local", "cloud"): the local and cloud panels sit side by side, and
/// identical enum editors for the same DP used to share a widget ID — clicks on
/// one ComboBox then toggled the other one's popup and the dropdown did not open.
pub fn value_editor(ui: &mut Ui, pal: &Palette, lang: Lang, state: &mut ValueEditorState, item: &SchemaItem, scope: &'static str) {
    ui.push_id(("value_editor", scope, state.key.clone()), |ui| {
        let type_l = item.type_lower();
        match type_l.as_str() {
            "boolean" => {
                ui.horizontal(|ui| {
                    let label = if state.bool_val { "true" } else { "false" };
                    ui.checkbox(&mut state.bool_val, RichText::new(label).font(theme::font_mono(13.0)));
                    widgets::muted(ui, pal, pick(lang, "(логическое значение)", "(boolean value)"));
                });
            }
            "integer" | "value" => {
                widgets::text_input(ui, &mut state.text, &catalog::value_placeholder(lang, item), false, 220.0);
                widgets::muted(ui, pal, &catalog::value_spec_summary(lang, item));
            }
            "enum" => {
                let options: Vec<String> = item
                    .values
                    .get("range")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                if options.is_empty() {
                    widgets::text_input(ui, &mut state.enum_val, pick(lang, "значение", "value"), false, 220.0);
                } else {
                    let selected_text = match catalog::enum_value_label(lang, &state.enum_val) {
                        Some(l) => format!("{} ({})", state.enum_val, l),
                        None => state.enum_val.clone(),
                    };
                    egui::ComboBox::from_id_salt(format!("editor_{scope}_enum_{}", state.key))
                        .selected_text(selected_text)
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            for opt in &options {
                                let label = match catalog::enum_value_label(lang, opt) {
                                    Some(l) => format!("{opt} — {l}"),
                                    None => opt.clone(),
                                };
                                ui.selectable_value(&mut state.enum_val, opt.clone(), label);
                            }
                        });
                }
            }
            "json" => {
                widgets::code_editor(ui, pal, &mut state.json_text, 5, ui.available_width().min(460.0));
                widgets::muted(ui, pal, pick(lang, "Введите JSON-объект или массив", "Enter a JSON object or array"));
            }
            _ => {
                widgets::text_input(ui, &mut state.text, &catalog::value_placeholder(lang, item), false, 260.0);
            }
        }
        if let Some(err) = &state.error {
            ui.label(RichText::new(err).color(pal.danger).font(theme::font_regular(12.0)));
        }
    });
}

impl App {
    pub fn view_tab_dps(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let pal = self.pal;
        let lang = self.lang;

        if device.schema.is_empty() {
            widgets::warning_box(
                ui,
                &pal,
                self.tr(
                    "Облачная схема датапоинтов для этого устройства недоступна. Ниже — значения, которые удалось получить локальным опросом (если он уже выполнялся).",
                    "No cloud DP schema is available for this device. Below are the values obtained by a local poll (if one has been run).",
                ),
            );
            ui.add_space(8.0);
            if let Some(snap) = snapshot {
                if snap.dps.is_empty() {
                    widgets::muted(ui, &pal, self.tr("Локальный опрос ещё не дал значений. Нажмите «Опросить локально».", "The local poll has not returned values yet. Click “Poll locally”."));
                } else {
                    let mut keys: Vec<&String> = snap.dps.keys().collect();
                    keys.sort_by_key(|k| k.parse::<i64>().unwrap_or(i64::MAX));
                    widgets::card(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            widgets::badge(ui, self.tr("DP вне облачной схемы", "DP outside the cloud schema"), pal.warning, pal.warning_soft);
                            widgets::muted(ui, &pal, self.tr("Эти датапоинты вернул локальный опрос, но их нет в облачной спецификации.", "These data points were returned by the local poll but are missing from the cloud specification."));
                        });
                        ui.add_space(4.0);
                        for k in keys {
                            let v = &snap.dps[k];
                            let s = serde_json::to_string(v).unwrap_or_default();
                            ui.horizontal(|ui| {
                                widgets::cell_label(ui, 60.0, 22.0, RichText::new(format!("DP {k}")).color(pal.muted).font(theme::font_mono(12.5)));
                                let reserve = 96.0;
                                let val_w = (ui.available_width() - reserve).max(50.0);
                                widgets::cell_label(ui, val_w, 22.0, RichText::new(&s).color(pal.text).font(theme::font_mono(12.5)));
                                widgets::copy_button(ui, &pal, &s, self.tr("Копировать", "Copy"));
                            });
                        }
                    });
                }
            } else {
                widgets::muted(ui, &pal, self.tr("Выполните локальный опрос, чтобы увидеть реальные DP.", "Run a local poll to see real DPs."));
            }
            return;
        }

        // Default selection.
        let selected_exists = self.selected_dp.as_ref().map(|dp| device.schema.iter().any(|i| &i.dp == dp)).unwrap_or(false);
        if !selected_exists {
            self.selected_dp = device.schema.first().map(|i| i.dp.clone());
        }

        // Undocumented local DPs (present in the last local poll but not in the cloud schema).
        let hidden_local = snapshot
            .map(|s| exports::hidden_dps(device, &s.dps))
            .unwrap_or_default();
        if !hidden_local.is_empty() {
            let ids: Vec<String> = hidden_local.iter().map(|(k, _)| k.clone()).collect();
            let mut map = serde_json::Map::new();
            for (k, v) in &hidden_local {
                map.insert(k.clone(), v.clone());
            }
            let json_text = exports::pretty_json(&serde_json::Value::Object(map));
            Frame::new()
                .fill(pal.warning_soft)
                .stroke(Stroke::new(1.0_f32, pal.warning.gamma_multiply(0.35)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        widgets::badge(ui, self.tr("Неописанные DP", "Undocumented DPs"), pal.warning, pal.warning_soft);
                        ui.label(
                            RichText::new(match lang {
                                Lang::Ru => format!("Локальный опрос вернул DP, которых нет в облачной схеме: {}", ids.join(", ")),
                                Lang::En => format!("The local poll returned DPs that are not in the cloud schema: {}", ids.join(", ")),
                            })
                            .color(pal.text)
                            .font(theme::font_regular(12.5)),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (k, v) in hidden_local.iter().take(24) {
                            let s = serde_json::to_string(v).unwrap_or_default();
                            let label = format!("DP {k} = {}", if s.chars().count() > 28 { format!("{}…", s.chars().take(27).collect::<String>()) } else { s });
                            widgets::badge(ui, &label, pal.text, pal.card_alt);
                        }
                        if hidden_local.len() > 24 {
                            widgets::badge(ui, &format!("+{}", hidden_local.len() - 24), pal.muted, pal.card_alt);
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        widgets::copy_button(ui, &pal, &json_text, self.tr("Копировать JSON скрытых DP", "Copy undocumented DP JSON"));
                        widgets::muted(ui, &pal, self.tr("Их можно отправить вручную во вкладке «Управление» или поймать изменения в «Обмене» (прослушивание).", "You can send them manually from the “Control” tab or watch changes in “Exchange” (live listening)."));
                    });
                });
            ui.add_space(8.0);
        }

        // Toolbar: search, filter, copy buttons
        let search_hint = self.tr("Поиск по DP, коду, описанию…", "Search by DP, code, description…");
        let writable_label = self.tr("Только управляемые", "Writable only");
        let copy_json_label = self.tr("Копировать JSON", "Copy JSON");
        let copy_table_label = self.tr("Копировать таблицу", "Copy table");
        let hidden_count = hidden_local.len();
        ui.horizontal_wrapped(|ui| {
            widgets::text_input(ui, &mut self.dps_search, search_hint, false, 240.0);
            ui.checkbox(&mut self.dps_writable_only, RichText::new(writable_label).font(theme::font_regular(13.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::secondary_button(ui, &pal, copy_json_label, true).clicked() {
                    let text = exports::schema_only_json(device, snapshot);
                    self.copy_text(ui.ctx(), &text);
                }
                if widgets::secondary_button(ui, &pal, copy_table_label, true).clicked() {
                    let text = exports::schema_only_text(lang, device, snapshot);
                    self.copy_text(ui.ctx(), &text);
                }
            });
        });
        ui.add_space(2.0);
        let dps_device_kind = self.device_kind(device);
        let generators_apply = dps_device_kind != DeviceKind::OtherGatewaySub;
        if generators_apply {
            ui.horizontal_wrapped(|ui| {
                if widgets::secondary_button(ui, &pal, self.tr("Копировать Z2M конвертер (.mjs)", "Copy Z2M converter (.mjs)"), true).clicked() {
                    let text = exports::zigbee2mqtt_converter(device, lang);
                    self.copy_text(ui.ctx(), &text);
                }
                if widgets::secondary_button(ui, &pal, self.tr("Копировать YAML tuya-local", "Copy tuya-local YAML"), true).clicked() {
                    let text = exports::tuya_local_yaml(device, lang);
                    self.copy_text(ui.ctx(), &text);
                }
                if widgets::secondary_button(ui, &pal, self.tr("Копировать YAML localtuya", "Copy localtuya YAML"), true).clicked() {
                    let ov = self.cache.overrides.get(&device.id).cloned();
                    let (lu_ip, lu_key, lu_ver) = if device.via_gateway() {
                        match self.gateway_for(device) {
                            Some(gw) => (self.effective_address(gw), gw.local_key.clone(), self.effective_version_for(gw)),
                            None => (String::new(), String::new(), "3.3".to_string()),
                        }
                    } else {
                        let ip = self.effective_address(device);
                        let ov_ip = ov.as_ref().map(|o| o.address.trim().to_string()).unwrap_or_default();
                        (
                            if ov_ip.is_empty() { ip } else { ov_ip },
                            device.local_key.clone(),
                            self.effective_version_for(device),
                        )
                    };
                    let text = exports::localtuya_yaml(device, &lu_ip, &lu_key, &lu_ver, lang);
                    self.copy_text(ui.ctx(), &text);
                }
            });
            ui.add_space(4.0);
        }

        let q = self.dps_search.trim().to_lowercase();
        let filtered: Vec<&SchemaItem> = device
            .schema
            .iter()
            .filter(|item| {
                if self.dps_writable_only && !item.is_writable() {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                let desc = catalog::code_description(lang, &item.code).unwrap_or("");
                let hay = format!("{} {} {} {} {}", item.dp, item.code, item.codes.join(" "), desc, catalog::humanize_code(&item.code)).to_lowercase();
                hay.contains(&q)
            })
            .collect();

        let total_w = ui.available_width();
        let two_cols = total_w >= 900.0;
        let left_w = if two_cols { (total_w * 0.55).clamp(440.0, 760.0) } else { total_w };
        let right_w = if two_cols { total_w - left_w - 12.0 } else { total_w };
        let panel_h = (ui.ctx().available_rect().height() - 300.0).clamp(400.0, 660.0);

        let table_ui = |ui: &mut Ui, app: &mut App| {
            ui.horizontal(|ui| {
                let text = if hidden_count > 0 {
                    match lang {
                        Lang::Ru => format!("Показано: {} / {} · вне облачной схемы: {}", filtered.len(), device.schema.len(), hidden_count),
                        Lang::En => format!("Shown: {} / {} · outside the cloud schema: {}", filtered.len(), device.schema.len(), hidden_count),
                    }
                } else {
                    format!("{}: {} / {}", app.tr("Показано", "Shown"), filtered.len(), device.schema.len())
                };
                ui.label(RichText::new(text).color(pal.muted).font(theme::font_regular(12.0)));
            });
            ui.add_space(2.0);
            let header_h = 26.0;
            let dp_w = 44.0;
            let type_w = 92.0;
            let val_w = 118.0;
            let acc_w = 40.0;
            let gaps = 32.0; // 4 gaps of 8 px between 5 columns
            let row_padding = 8.0;
            let row_inner_w = (ui.available_width() - row_padding * 2.0).max(200.0);
            let code_w = (row_inner_w - dp_w - type_w - val_w - acc_w - gaps).max(120.0);
            // Header: same horizontal padding (8 px), same cell widths and the same
            // left alignment as the rows below, so every column lines up exactly.
            {
                let header_cell = |ui: &mut Ui, w: f32, text: &str| {
                    widgets::cell_label(
                        ui,
                        w,
                        header_h,
                        RichText::new(text).color(pal.faint).font(theme::font_medium(11.5)),
                    );
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add_space(row_padding);
                    header_cell(ui, dp_w, "DP");
                    header_cell(ui, code_w, app.tr("Код / описание", "Code / description"));
                    header_cell(ui, type_w, app.tr("Тип", "Type"));
                    header_cell(ui, val_w, app.tr("Значение", "Value"));
                    header_cell(ui, acc_w, app.tr("Дост.", "Acc."));
                    ui.add_space(row_padding);
                });
            }
            ui.separator();

            let list_h = (panel_h - 64.0).max(240.0);
            egui::ScrollArea::vertical()
                .id_salt(("dp_table_scroll", device.id.as_str()))
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.add_space(10.0);
                        widgets::muted(ui, &pal, app.tr("Нет датапоинтов под текущий фильтр", "No data points match the filter"));
                    }
                    for item in &filtered {
                        let selected = app.selected_dp.as_deref() == Some(item.dp.as_str());
                        let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 44.0));
                        let hovered = ui.rect_contains_pointer(rect);
                        let bg = if selected {
                            pal.accent_soft
                        } else if hovered {
                            pal.card_alt
                        } else {
                            Color32::TRANSPARENT
                        };
                        if bg != Color32::TRANSPARENT {
                            ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
                        }
                        if selected {
                            ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, pal.accent.gamma_multiply(0.45)), egui::StrokeKind::Inside);
                        }
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let inner = rect.shrink2(egui::vec2(row_padding, 4.0));
                        ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            widgets::cell_label(ui, dp_w, 22.0, RichText::new(&item.dp).color(pal.text).font(theme::font_mono(13.0)));
                            let desc = catalog::code_description(lang, &item.code).map(|s| s.to_string()).unwrap_or_else(|| catalog::humanize_code(&item.code));
                            ui.allocate_ui_with_layout(egui::vec2(code_w, 36.0), Layout::top_down(Align::LEFT), |ui| {
                                ui.set_min_width(code_w);
                                ui.set_max_width(code_w);
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(Label::new(RichText::new(&item.code).color(pal.text).font(theme::font_medium(13.0))).truncate());
                                ui.add(Label::new(RichText::new(desc).color(pal.muted).font(theme::font_regular(11.5))).truncate());
                            });
                            widgets::cell_label(ui, type_w, 22.0, RichText::new(catalog::short_type(lang, item)).color(pal.muted).font(theme::font_regular(12.0)));
                            let local_v = exports::local_value(snapshot, item);
                            let value_text = match local_v.or_else(|| device.cloud_value(item)) {
                                Some(v) => catalog::format_value_typed(lang, item, v),
                                None => "—".to_string(),
                            };
                            let val_color = if local_v.is_some() { pal.text } else if device.cloud_value(item).is_some() { pal.muted } else { pal.faint };
                            widgets::cell_label(ui, val_w, 22.0, RichText::new(value_text).color(val_color).font(theme::font_regular(12.5)));
                            let (acc_text, acc_color) = if item.is_writable() {
                                (app.tr("RW", "RW"), pal.accent)
                            } else {
                                (app.tr("R", "R"), pal.faint)
                            };
                            widgets::cell_label(ui, acc_w, 22.0, RichText::new(acc_text).color(acc_color).font(theme::font_semibold(11.5)));
                        });
                        // The click target is registered after the content, so labels
                        // inside the row can never swallow the click.
                        let resp = ui.interact(rect, ui.make_persistent_id(("dp_row", device.id.as_str(), item.dp.as_str())), Sense::click());
                        if resp.clicked() {
                            app.selected_dp = Some(item.dp.clone());
                        }
                        ui.add_space(2.0);
                    }
                });
        };

        if two_cols {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(left_w, panel_h), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(left_w);
                    ui.set_height(panel_h);
                    table_ui(ui, self);
                });
                ui.add_space(12.0);
                ui.allocate_ui_with_layout(egui::vec2(right_w, panel_h), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(right_w);
                    ui.set_height(panel_h);
                    egui::ScrollArea::vertical()
                        .id_salt(("dp_detail_scroll", device.id.as_str()))
                        .max_height(panel_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if let Some(dp) = self.selected_dp.clone() {
                                if let Some(item) = device.schema.iter().find(|i| i.dp == dp).cloned() {
                                    self.dp_detail_panel(ui, device, snapshot, &item);
                                }
                            }
                        });
                });
            });
        } else {
            ui.allocate_ui_with_layout(egui::vec2(total_w, panel_h), Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(total_w);
                table_ui(ui, self);
            });
            ui.add_space(10.0);
            if let Some(dp) = self.selected_dp.clone() {
                if let Some(item) = device.schema.iter().find(|i| i.dp == dp).cloned() {
                    self.dp_detail_panel(ui, device, snapshot, &item);
                }
            }
        }
    }

    fn dp_detail_panel(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>, item: &SchemaItem) {
        let pal = self.pal;
        let lang = self.lang;
        let local_v = exports::local_value(snapshot, item).cloned();
        let cloud_v = device.cloud_value(item).cloned();

        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("DP {} · {}", item.dp, item.code)).color(pal.text).font(theme::font_semibold(16.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::badge(ui, &catalog::short_type(lang, item), pal.accent, pal.accent_soft);
                });
            });
            let desc = catalog::code_description(lang, &item.code);
            ui.add(
                egui::Label::new(
                    RichText::new(match desc {
                        Some(d) => d.to_string(),
                        None => format!("{} {}", catalog::humanize_code(&item.code), self.tr("(нет в справочнике — показано имя кода)", "(not in the built-in dictionary — showing the code name)")),
                    })
                    .color(pal.text)
                    .font(theme::font_regular(13.5)),
                )
                .wrap(),
            );
            ui.add_space(2.0);
            widgets::muted(ui, &pal, &format!("{}: {}", self.tr("Доступ", "Access"), catalog::access_label(lang, item)));
            if item.codes.len() > 1 {
                widgets::muted(ui, &pal, &format!("{}: {}", self.tr("Коды", "Codes"), item.codes.join(", ")));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::small_button(ui, &pal, self.tr("Копировать DP", "Copy DP")).clicked() {
                    self.copy_text(ui.ctx(), &item.dp);
                }
                if widgets::small_button(ui, &pal, self.tr("Копировать код", "Copy code")).clicked() {
                    self.copy_text(ui.ctx(), &item.code);
                }
                if widgets::small_button(ui, &pal, self.tr("Копировать строку JSON", "Copy JSON row")).clicked() {
                    let row = serde_json::json!({
                        "dp": item.dp, "code": item.code, "type": item.type_name, "values": item.values,
                        "in_status": item.in_status, "in_functions": item.in_functions,
                        "cloud_value": cloud_v, "local_value": local_v,
                    });
                    self.copy_text(ui.ctx(), &exports::pretty_json(&row));
                }
            });
            ui.add_space(6.0);

            // Specification
            widgets::soft_card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(self.tr("Допустимые значения и формат", "Allowed values and format")).color(pal.muted).font(theme::font_medium(12.0)));
                ui.add(egui::Label::new(RichText::new(catalog::value_spec_summary(lang, item)).color(pal.text).font(theme::font_regular(13.0))).wrap());
                let pretty = exports::pretty_json(&item.values);
                if pretty.trim() != "{}" {
                    ui.add_space(4.0);
                    ui.collapsing(self.tr("Сырые values из облака", "Raw cloud values"), |ui| {
                        ui.horizontal(|ui| {
                            widgets::copy_button(ui, &pal, &pretty, self.tr("Копировать", "Copy"));
                        });
                        Frame::new().fill(pal.code_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(Label::new(RichText::new(&pretty).color(pal.text).font(theme::font_mono(11.5))).wrap());
                        });
                    });
                }
            });
            ui.add_space(8.0);

            // Values
            ui.label(RichText::new(self.tr("Текущие значения", "Current values")).color(pal.text).font(theme::font_semibold(13.5)));
            ui.add_space(2.0);
            value_block(ui, &pal, self.tr("Облако (getstatus)", "Cloud (getstatus)"), cloud_v.as_ref(), item, lang, None);
            value_block(ui, &pal, self.tr("Локально (последний опрос)", "Local (last poll)"), local_v.as_ref(), item, lang, snapshot.map(|s| s.at.as_str()));
            ui.add_space(8.0);

            if item.is_writable() {
                ui.label(RichText::new(self.tr("Быстрая команда (локально)", "Quick command (local)")).color(pal.text).font(theme::font_semibold(13.5)));
                ui.add_space(2.0);
                let prefill = local_v.as_ref().or(cloud_v.as_ref());
                self.dp_editor.sync(item, prefill);
                value_editor(ui, &pal, lang, &mut self.dp_editor, item, "dp");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let busy = self.local_req.is_some();
                    if widgets::primary_button(ui, &pal, self.tr("Отправить на устройство", "Send to device"), !busy).clicked() {
                        match self.dp_editor.parse(item, lang) {
                            Ok(value) => {
                                self.dp_editor.error = None;
                                let dev_id = device.id.clone();
                                let dp = item.dp.clone();
                                let t = item.type_name.clone();
                                self.start_local_set_value(&dev_id, &dp, value, t.as_deref());
                            }
                            Err(e) => self.dp_editor.error = Some(e),
                        }
                    }
                    let cur = local_v.as_ref().or(cloud_v.as_ref()).cloned();
                    if widgets::small_button(ui, &pal, self.tr("Взять текущее", "Use current")).clicked() {
                        self.dp_editor.load(item, cur.as_ref());
                    }
                    if widgets::small_button(ui, &pal, self.tr("Открыть в «Управлении»", "Open in Control")).clicked() {
                        self.cmd_dp = item.dp.clone();
                        self.cmd_editor.key.clear();
                        self.tab = DeviceTab::Commands;
                    }
                });
            } else {
                widgets::muted(
                    ui,
                    &pal,
                    self.tr(
                        "По облачной схеме этот DP только для чтения. При необходимости его всё равно можно отправить во вкладке «Управление».",
                        "This DP is read-only in the cloud schema. You can still try sending it from the Control tab if needed.",
                    ),
                );
            }

            ui.add_space(6.0);
            ui.collapsing(self.tr("Исходные записи спецификации (JSON)", "Raw specification entries (JSON)"), |ui| {
                let raw = serde_json::to_value(&item.raw).unwrap_or(serde_json::Value::Null);
                let pretty = exports::pretty_json(&raw);
                ui.horizontal(|ui| {
                    widgets::copy_button(ui, &pal, &pretty, self.tr("Копировать", "Copy"));
                });
                Frame::new().fill(pal.code_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(Label::new(RichText::new(&pretty).color(pal.text).font(theme::font_mono(11.5))).wrap());
                });
            });
        });
    }
}

fn value_block(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    value: Option<&serde_json::Value>,
    item: &SchemaItem,
    lang: Lang,
    note: Option<&str>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{label}:")).color(pal.muted).font(theme::font_regular(12.5)));
        match value {
            Some(v) => {
                let formatted = catalog::format_value_typed(lang, item, v);
                let raw = serde_json::to_string(v).unwrap_or_default();
                ui.add(Label::new(RichText::new(&formatted).color(pal.text).font(theme::font_medium(13.0))));
                if raw != formatted {
                    ui.add(Label::new(RichText::new(format!("[{raw}]")).color(pal.faint).font(theme::font_mono(11.5))));
                }
                widgets::copy_button(ui, pal, &raw, pick(lang, "Копировать", "Copy"));
            }
            None => {
                ui.label(RichText::new("—").color(pal.faint).font(theme::font_regular(13.0)));
            }
        }
        if let Some(n) = note {
            ui.label(RichText::new(format!("· {n}")).color(pal.faint).font(theme::font_regular(11.5)));
        }
    });
}
