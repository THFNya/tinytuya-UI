//! Device "Overview" tab.

use crate::catalog;
use crate::exports;
use crate::i18n::device_error_text;
use crate::models::*;
use crate::state::*;
use crate::theme;
use crate::widgets;
use crate::views::format_iso;
use eframe::egui::{self, Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

impl App {
    pub fn view_tab_overview(&mut self, ui: &mut egui::Ui, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let pal = self.pal;
        let lang = self.lang;
        let col_w = ((ui.available_width() - 12.0) / 2.0).max(340.0);
        let two_cols = ui.available_width() >= 820.0;

        let render_left = |ui: &mut egui::Ui, app: &mut App| {
            // ---- Identity card ----
            widgets::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_title(ui, &pal, app.tr("Устройство", "Device"));
                ui.add_space(4.0);
                let copy_l = app.tr("Копировать", "Copy");
                widgets::kv_row(ui, &pal, app.tr("Название", "Name"), &device.name, false, Some(&device.name), copy_l);
                widgets::kv_row(ui, &pal, "Device ID", &device.id, true, Some(&device.id), copy_l);
                // Local key row: same label column as other fields, value, then
                // "Show/Hide" and "Copy" buttons aligned to the right.  The value
                // cell gets an explicit width with room reserved for BOTH buttons,
                // so a long key can never run under (or "shine through") them.
                let device_kind = app.device_kind(device);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 0.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        widgets::cell_label(
                            ui,
                            172.0,
                            20.0,
                            RichText::new("Local Key").color(pal.muted).font(theme::font_regular(13.0)),
                        );
                        if device.local_key.is_empty() {
                            let text = if device.via_gateway() {
                                app.tr("ключ шлюза (CID)", "gateway key (via CID)")
                            } else {
                                app.tr("нет данных", "not available")
                            };
                            ui.add(
                                egui::Label::new(RichText::new(text).color(pal.faint).font(theme::font_regular(13.0)))
                                    .truncate(),
                            )
                            .on_hover_text(app.tr(
                                "У дочерних устройств шлюза нет собственного Local Key: используются IP, ключ и версия протокола родительского шлюза (gateway_id), а команда адресуется по CID (node_id).",
                                "Gateway child devices have no local key of their own: the parent gateway's IP, key and protocol version are used, and commands are addressed by CID (node_id).",
                            ));
                        } else {
                            let toggle = if app.show_key { app.tr("Скрыть", "Hide") } else { app.tr("Показать", "Show") };
                            let btn_font = theme::font_medium(12.0);
                            let tw = ui.painter().layout_no_wrap(toggle.to_string(), btn_font.clone(), pal.muted).size().x + 16.0;
                            let cw = ui.painter().layout_no_wrap(copy_l.to_string(), btn_font, pal.muted).size().x + 12.0;
                            // Reserve the exact room for both buttons (they are drawn
                            // right-to-left in the remaining space) plus the layout gap.
                            let reserve = tw + cw + 8.0 + 8.0;
                            let val_w = (ui.available_width() - reserve).max(40.0);
                            let key_text = if app.show_key {
                                device.local_key.clone()
                            } else {
                                "••••••••••••".to_string()
                            };
                            widgets::cell_label(
                                ui,
                                val_w,
                                20.0,
                                RichText::new(key_text).color(pal.text).font(theme::font_mono(12.0)),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::small_button(ui, &pal, copy_l).clicked() {
                                    app.copy_text(ui.ctx(), &device.local_key);
                                }
                                if widgets::small_button(ui, &pal, toggle).clicked() {
                                    app.show_key = !app.show_key;
                                    app.settings.hide_key = !app.show_key;
                                    app.save_settings_now();
                                }
                            });
                        }
                    },
                );
                if device.via_gateway() {
                    let note = match device_kind {
                        DeviceKind::OtherGatewaySub => app.tr(
                            "Виртуальное устройство IR/RF-шлюза (не Zigbee): собственного IP нет, локальные опрос и команды идут через родительский шлюз — используются его IP, Local Key и версия протокола, команда адресуется по CID (node_id).",
                            "Virtual device of an IR/RF gateway (not Zigbee): it has no own IP; local polling and commands go through the parent gateway using its IP, local key and protocol version, addressed by CID (node_id).",
                        ),
                        _ => app.tr(
                            "Zigbee-устройство: используются IP, ключ и версия протокола шлюза (gateway_id), команда адресуется по CID (node_id). Кнопки локального опроса и команд работают через шлюз.",
                            "Zigbee device: the gateway's IP, key and protocol version (gateway_id) are used, and commands are addressed by CID (node_id). Local poll and control buttons work through the gateway.",
                        ),
                    };
                    ui.add(
                        egui::Label::new(RichText::new(note).color(pal.faint).font(theme::font_regular(11.5))).wrap(),
                    );
                }
                widgets::kv_row(ui, &pal, app.tr("Продукт", "Product"), &device.product_name, false, if device.product_name.is_empty() { None } else { Some(&device.product_name) }, copy_l);
                widgets::kv_row(ui, &pal, "Product ID", &device.product_id, true, if device.product_id.is_empty() { None } else { Some(&device.product_id) }, copy_l);
                widgets::kv_row(ui, &pal, app.tr("Категория", "Category"), &catalog::category_label(lang, &device.category), false, if device.category.is_empty() { None } else { Some(&device.category) }, copy_l);
                widgets::kv_row(ui, &pal, "Model", &device.model, true, if device.model.is_empty() { None } else { Some(&device.model) }, copy_l);
                widgets::kv_row(ui, &pal, "MAC", &device.mac, true, if device.mac.is_empty() { None } else { Some(&device.mac) }, copy_l);
                widgets::kv_row(ui, &pal, "UUID", &device.uuid, true, if device.uuid.is_empty() { None } else { Some(&device.uuid) }, copy_l);
                widgets::kv_row(ui, &pal, "SN", &device.sn, true, if device.sn.is_empty() { None } else { Some(&device.sn) }, copy_l);
                if device.sub || !device.node_id.is_empty() {
                    widgets::kv_row(ui, &pal, "node_id (CID)", &device.node_id, true, if device.node_id.is_empty() { None } else { Some(&device.node_id) }, copy_l);
                    widgets::kv_row(ui, &pal, "gateway_id", &device.gateway_id, true, if device.gateway_id.is_empty() { None } else { Some(&device.gateway_id) }, copy_l);
                }
                if !device.uid.is_empty() {
                    widgets::kv_row(ui, &pal, "UID", &device.uid, true, Some(&device.uid), copy_l);
                }
                widgets::kv_row(ui, &pal, app.tr("Обновлено из облака", "Cloud fetched"), &format_iso(&device.fetched_at), false, None, copy_l);
            });

            ui.add_space(10.0);

            // ---- Home Assistant / Z2M / tuya-local helper ----
            let device_kind = app.device_kind(device);
            let is_virtual_gateway_child = device_kind == DeviceKind::OtherGatewaySub;
            widgets::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let section = if is_virtual_gateway_child {
                    app.tr("Для работы с DP и Home Assistant", "For DP work and Home Assistant")
                } else {
                    app.tr("Для Home Assistant, Zigbee2MQTT и tuya-local", "For Home Assistant, Zigbee2MQTT and tuya-local")
                };
                widgets::section_title(ui, &pal, section);
                ui.add_space(4.0);
                let helper_text = match device_kind {
                    DeviceKind::ZigbeeSub => app.tr(
                        "Zigbee-устройство: для Zigbee2MQTT сгенерируйте внешний конвертер (.mjs) из облачной схемы DP — в нём уже есть exposes, типы и конвертеры scale/enum. Для Home Assistant подойдёт YAML-заготовка tuya-local. Local Key, Device ID, IP и версия протокола берутся у родительского шлюза.",
                        "Zigbee device: generate a Zigbee2MQTT external converter (.mjs) from the cloud DP schema — exposes, types and scale/enum converters are already filled in. For Home Assistant use the tuya-local YAML template. The local key, device ID, IP and protocol version come from the parent gateway.",
                    ),
                    DeviceKind::OtherGatewaySub => app.tr(
                        "Виртуальное устройство IR/RF-шлюза (не Zigbee): например, кондиционер или ТВ, добавленный к ИК-пульту. Собственного IP нет, локальные команды идут через родительский шлюз; шаблоны Zigbee2MQTT и YAML для него не формируются. Схема DP доступна в таблице и JSON.",
                        "Virtual device of an IR/RF gateway (not Zigbee): e.g. an air conditioner or TV added to an IR remote. It has no own IP and local commands go through the parent gateway; Zigbee2MQTT and YAML templates are not generated for it. The DP schema is available as a table and JSON.",
                    ),
                    _ => app.tr(
                        "Local Key, Device ID, IP и версия протокола нужны для LocalTuya / Home Assistant. Схема DP также преобразуется в заготовки Zigbee2MQTT (.mjs) и tuya-local (YAML). JSON ниже содержит все сырые ответы облака.",
                        "The local key, device ID, IP and protocol version are what LocalTuya / Home Assistant need. The DP schema can also be turned into Zigbee2MQTT (.mjs) and tuya-local (YAML) templates. The JSON export contains every raw cloud response.",
                    ),
                };
                ui.add(
                    egui::Label::new(RichText::new(helper_text).color(pal.muted).font(theme::font_regular(12.5))).wrap(),
                );
                ui.add_space(6.0);
                let ov = app.cache.overrides.get(&device.id).cloned();
                let (lu_ip, lu_key, lu_ver) = if device.via_gateway() {
                    match app.gateway_for(device) {
                        Some(gw) => (
                            app.effective_address(gw),
                            gw.local_key.clone(),
                            app.effective_version_for(gw),
                        ),
                        None => (String::new(), String::new(), "3.3".to_string()),
                    }
                } else {
                    let ip = app.effective_address(device);
                    let ov_ip = ov.as_ref().map(|o| o.address.trim().to_string()).unwrap_or_default();
                    (
                        if ov_ip.is_empty() { ip } else { ov_ip },
                        device.local_key.clone(),
                        app.effective_version_for(device),
                    )
                };
                ui.horizontal_wrapped(|ui| {
                    let ov_ref = ov.as_ref();
                    if !is_virtual_gateway_child {
                        if widgets::secondary_button(ui, &pal, app.tr("Копировать Z2M конвертер (.mjs)", "Copy Z2M converter (.mjs)"), true).clicked() {
                            let text = exports::zigbee2mqtt_converter(device, lang);
                            app.copy_text(ui.ctx(), &text);
                        }
                        if widgets::secondary_button(ui, &pal, app.tr("Копировать YAML tuya-local", "Copy tuya-local YAML"), true).clicked() {
                            let text = exports::tuya_local_yaml(device, lang);
                            app.copy_text(ui.ctx(), &text);
                        }
                        if widgets::secondary_button(ui, &pal, app.tr("Копировать YAML localtuya", "Copy localtuya YAML"), true).clicked() {
                            let text = exports::localtuya_yaml(device, &lu_ip, &lu_key, &lu_ver, lang);
                            app.copy_text(ui.ctx(), &text);
                        }
                    }
                    if widgets::secondary_button(ui, &pal, app.tr("Копировать Local Key", "Copy local key"), !device.local_key.is_empty()).clicked() {
                        app.copy_text(ui.ctx(), &device.local_key);
                    }
                    if widgets::secondary_button(ui, &pal, app.tr("Копировать ID", "Copy ID"), true).clicked() {
                        app.copy_text(ui.ctx(), &device.id);
                    }
                    if widgets::secondary_button(ui, &pal, app.tr("Копировать devices.json", "Copy devices.json entry"), true).clicked() {
                        let json = exports::device_short_json(device, snapshot, ov_ref);
                        app.copy_text(ui.ctx(), &json);
                    }
                    if widgets::secondary_button(ui, &pal, app.tr("Копировать таблицу DP", "Copy DP table"), true).clicked() {
                        let text = exports::schema_only_text(lang, device, snapshot);
                        app.copy_text(ui.ctx(), &text);
                    }
                    if widgets::secondary_button(ui, &pal, app.tr("Копировать схему JSON", "Copy schema JSON"), true).clicked() {
                        let text = exports::schema_only_json(device, snapshot);
                        app.copy_text(ui.ctx(), &text);
                    }
                });
            });
        };

        let render_right = |ui: &mut egui::Ui, app: &mut App| {
            // ---- Connection card ----
            let latest_session = app.sessions.get(&device.id).and_then(|v| v.first()).cloned();
            if device.via_gateway() {
                // Child of a gateway (Zigbee sub-device or virtual IR/RF device): no own
                // IP.  Show the parent gateway (IP, key, protocol version, CID) instead
                // of the LAN discovery block.
                let gateway = app.gateway_for(device).cloned();
                let child_kind = app.device_kind(device);
                widgets::card(&pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let title = match child_kind {
                        DeviceKind::OtherGatewaySub => app.tr(
                            "Подключение через шлюз (IR/RF, виртуальное)",
                            "Connection via the gateway (IR/RF, virtual)",
                        ),
                        _ => app.tr("Подключение через шлюз Zigbee", "Connection via the Zigbee gateway"),
                    };
                    widgets::section_title(ui, &pal, title);
                    ui.add_space(4.0);
                    let copy_l = app.tr("Копировать", "Copy");
                    widgets::kv_row(ui, &pal, "CID (node_id)", &device.node_id, true, if device.node_id.is_empty() { None } else { Some(&device.node_id) }, copy_l);
                    widgets::kv_row(ui, &pal, "gateway_id", &device.gateway_id, true, if device.gateway_id.is_empty() { None } else { Some(&device.gateway_id) }, copy_l);
                    if let Some(gw) = &gateway {
                        let gw_name = if gw.name.trim().is_empty() { gw.id.as_str() } else { gw.name.trim() };
                        widgets::kv_row(ui, &pal, app.tr("Шлюз (Gateway)", "Gateway"), gw_name, false, Some(&gw.id), copy_l);
                        let gw_ip = app.effective_address(gw);
                        widgets::kv_row(ui, &pal, app.tr("IP шлюза", "Gateway IP"), &gw_ip, true, if gw_ip.is_empty() { None } else { Some(&gw_ip) }, copy_l);
                        let gw_ver = app.effective_version_for(gw);
                        let gw_ver_label = if gw_ver.trim_start_matches(['v', 'V']) == gw_ver.trim() { format!("v{}", gw_ver.trim()) } else { gw_ver.trim().to_string() };
                        widgets::kv_row(ui, &pal, app.tr("Протокол шлюза", "Gateway protocol"), &gw_ver_label, true, Some(gw_ver.trim()), copy_l);
                        let key_text = if gw.local_key.trim().is_empty() {
                            app.tr("нет данных", "not available").to_string()
                        } else {
                            app.tr("есть (в карточке шлюза)", "available (in the gateway card)").to_string()
                        };
                        widgets::kv_row(ui, &pal, app.tr("Local Key шлюза", "Gateway local key"), &key_text, false, if gw.local_key.trim().is_empty() { None } else { Some(gw.local_key.as_str()) }, copy_l);
                        if app.demo_mode {
                            // Demo devices have fictional IPs: still show the fields above.
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if widgets::secondary_button(ui, &pal, app.tr("Открыть шлюз", "Open gateway"), true).clicked() {
                                app.on_device_selected(ui.ctx(), &gw.id);
                            }
                            let busy = app.local_req.is_some();
                            if widgets::secondary_button(ui, &pal, app.tr("Опросить через шлюз", "Poll via gateway"), !busy).clicked() {
                                app.start_local_status(&device.id);
                            }
                        });
                    } else {
                        ui.add_space(4.0);
                        let msg = if device.gateway_id.trim().is_empty() {
                            app.tr(
                                "У дочернего устройства не указан gateway_id, поэтому неизвестно, через какой шлюз им управлять. Обновите данные из облака.",
                                "This gateway child has no gateway_id, so its gateway is unknown. Refresh the data from the cloud.",
                            )
                            .to_string()
                        } else {
                            match lang {
                                crate::i18n::Lang::Ru => format!(
                                    "Родительский шлюз {} не найден в списке устройств. Обновите список из облака — без шлюза локальные опрос и команды для дочернего устройства недоступны.",
                                    device.gateway_id.trim()
                                ),
                                crate::i18n::Lang::En => format!(
                                    "The parent gateway {} is not in the device list. Sync from the cloud — without the gateway, local polling and commands for this child device are unavailable.",
                                    device.gateway_id.trim()
                                ),
                            }
                        };
                        widgets::warning_box(ui, &pal, &msg);
                    }
                    if let Some(snap) = snapshot {
                        let status = if snap.ok { app.tr("отвечает", "reachable") } else { app.tr("не отвечает", "unreachable") };
                        widgets::kv_row(ui, &pal, app.tr("Последний опрос", "Last poll"), &format!("{} · {} · {}", snap.at, status, if snap.address.is_empty() { "—" } else { &snap.address }), false, None, copy_l);
                        if let Some(v) = snap.version {
                            let via = app.tr("через шлюз", "via gateway");
                            let via_type = match snap.dev_type.as_str() {
                                "ir_rf" => "IR/RF",
                                "zigbee" => "Zigbee",
                                "gateway" => app.tr("шлюз", "gateway"),
                                other => other,
                            };
                            widgets::kv_row(ui, &pal, app.tr("Локальный протокол", "Local protocol"), &format!("v{v:.1} · {via} · {via_type}"), true, None, copy_l);
                        }
                        if let Some(e) = &snap.error {
                            ui.add_space(4.0);
                            app_small_error(ui, &pal, e);
                            if let Some(sess) = &latest_session {
                                if !sess.ok {
                                    ui.add_space(4.0);
                                    crate::views::exchange::compact_exchange(
                                        ui,
                                        &pal,
                                        lang,
                                        &sess.result,
                                        sess.at.as_str(),
                                        true,
                                    );
                                }
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if widgets::ghost_button(ui, &pal, app.tr("Открыть настройки подключения", "Open connection settings")).clicked() {
                            app.tab = DeviceTab::Commands;
                        }
                    });
                });
            } else {
            widgets::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_title(ui, &pal, app.tr("Подключение", "Connection"));
                ui.add_space(4.0);
                let copy_l = app.tr("Копировать", "Copy");
                let lan_missing_at = app.cache.lan_missing.get(&device.id).cloned();
                let cloud_status = match device.online_cloud {
                    Some(true) => app.tr("в сети", "online").to_string(),
                    Some(false) => app.tr("не в сети", "offline").to_string(),
                    None => app.tr("неизвестно", "unknown").to_string(),
                };
                widgets::kv_row(ui, &pal, app.tr("Статус в облаке", "Cloud status"), &cloud_status, false, None, copy_l);
                widgets::kv_row(ui, &pal, app.tr("IP из облака", "Cloud IP"), &device.ip, true, if device.ip.is_empty() { None } else { Some(&device.ip) }, copy_l);
                widgets::kv_row(ui, &pal, app.tr("Предыдущий IP", "Previous IP"), &device.last_ip, true, if device.last_ip.is_empty() { None } else { Some(&device.last_ip) }, copy_l);
                let effective_addr = app.effective_address(device);
                widgets::kv_row(ui, &pal, app.tr("Локальный IP", "Local IP"), &effective_addr, true, if effective_addr.is_empty() { None } else { Some(&effective_addr) }, copy_l);
                let eff_ver = app.effective_version_for(device);
                widgets::kv_row(ui, &pal, app.tr("Версия протокола", "Protocol version"), &eff_ver, true, Some(&eff_ver), copy_l);
                let children = app.gateway_children_count(device);
                if children > 0 {
                    let label = format!("{children} · {}", app.gateway_role_label(device));
                    widgets::kv_row(ui, &pal, app.tr("Дочерние устройства", "Child devices"), &label, false, None, copy_l);
                }
                if let Some(d) = app.cache.discovered.get(&device.id).cloned() {
                    let found = format!("{} · v{}", d.ip, if d.version.is_empty() { "?" } else { &d.version });
                    widgets::kv_row(ui, &pal, app.tr("Найдено в LAN", "Discovered on LAN"), &found, true, Some(&d.ip), copy_l);
                } else if let Some(at) = &lan_missing_at {
                    let not_found = format!("{} · {}", app.tr("не найден в сети", "not found on LAN"), at);
                    widgets::kv_row(ui, &pal, app.tr("LAN-поиск", "LAN discovery"), &not_found, false, None, copy_l);
                }
                if let Some(snap) = snapshot {
                    let status = if snap.ok { app.tr("отвечает", "reachable") } else { app.tr("не отвечает", "unreachable") };
                    widgets::kv_row(ui, &pal, app.tr("Последний опрос", "Last poll"), &format!("{} · {} · {}", snap.at, status, if snap.address.is_empty() { "—" } else { &snap.address }), false, None, copy_l);
                    if let Some(v) = snap.version {
                        widgets::kv_row(ui, &pal, app.tr("Локальный протокол", "Local protocol"), &format!("v{v:.1} · {}", snap.dev_type), true, None, copy_l);
                    }
                    if let Some(at) = &lan_missing_at {
                        ui.add_space(4.0);
                        app_small_error(
                            ui,
                            &pal,
                            &format!(
                                "{} ({}). {}",
                                app.tr(
                                    "Устройство не найдено в локальной сети при последнем поиске",
                                    "The device was not found on LAN during the last discovery",
                                ),
                                at,
                                app.tr(
                                    "Возможно, оно выключено или находится в другой сети. Нажмите «Найти в сети» или «Опросить локально», чтобы проверить снова.",
                                    "It may be powered off or on another network. Use “Find on LAN” or “Poll locally” to check again.",
                                )
                            ),
                        );
                    } else if let Some(e) = &snap.error {
                        ui.add_space(4.0);
                        app_small_error(ui, &pal, e);
                        if let Some(sess) = &latest_session {
                            if !sess.ok {
                                ui.add_space(4.0);
                                crate::views::exchange::compact_exchange(
                                    ui,
                                    &pal,
                                    lang,
                                    &sess.result,
                                    sess.at.as_str(),
                                    true,
                                );
                            }
                        }
                    }
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::secondary_button(ui, &pal, app.tr("Найти в сети", "Find on LAN"), app.discover_req.is_none() && app.find_req.is_none()).clicked() {
                        app.start_discover(Some(device.id.clone()));
                    }
                    if widgets::secondary_button(ui, &pal, app.tr("Опросить локально", "Poll locally"), app.local_req.is_none()).clicked() {
                        app.start_local_status(&device.id);
                    }
                    if widgets::ghost_button(ui, &pal, app.tr("Открыть настройки подключения", "Open connection settings")).clicked() {
                        app.tab = DeviceTab::Commands;
                    }
                });
            });
            }

            ui.add_space(10.0);

            // ---- Schema summary card ----
            widgets::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_title(ui, &pal, app.tr("Сводка по датапоинтам", "Data point summary"));
                ui.add_space(4.0);
                let total = device.schema.len();
                let writable = device.schema.iter().filter(|i| i.is_writable()).count();
                let readonly = device.schema.iter().filter(|i| i.is_reportable() && !i.is_writable()).count();
                let catalog_known = device.schema.iter().filter(|i| catalog::code_description(lang, &i.code).is_some()).count();
                ui.horizontal_wrapped(|ui| {
                    stat_chip(ui, &pal, &total.to_string(), app.tr("всего DP", "total DPs"));
                    stat_chip(ui, &pal, &writable.to_string(), app.tr("управляемых", "writable"));
                    stat_chip(ui, &pal, &readonly.to_string(), app.tr("только чтение", "read-only"));
                    stat_chip(ui, &pal, &format!("{catalog_known}/{total}"), app.tr("с описанием", "described"));
                });
                let hidden = snapshot
                    .map(|s| exports::hidden_dps(device, &s.dps))
                    .unwrap_or_default();
                if !hidden.is_empty() {
                    ui.add_space(4.0);
                    let ids: Vec<&str> = hidden.iter().map(|(k, _)| k.as_str()).collect();
                    let text = match lang {
                        crate::i18n::Lang::Ru => format!(
                            "Локально получены DP вне облачной схемы: {} — вероятно, скрытые/сервисные. Подробности во вкладках «Датапоинты» и «Обмен».",
                            ids.join(", ")
                        ),
                        crate::i18n::Lang::En => format!(
                            "The local poll returned DPs that are not in the cloud schema: {} — likely hidden/service DPs. See “Data points” and “Exchange” for details.",
                            ids.join(", ")
                        ),
                    };
                    widgets::warning_box(ui, &pal, &text);
                }
                ui.add_space(4.0);
                if total == 0 {
                    widgets::warning_box(
                        ui,
                        &pal,
                        app.tr(
                            "Облако не вернуло схему датапоинтов. У некоторых устройств (например, Zigbee sub-устройств или простых розеток) спецификация недоступна через API — локальный опрос покажет реальные DP.",
                            "The cloud did not return a DP schema. Some devices (e.g. Zigbee sub-devices or simple plugs) do not expose a specification via the API — a local poll still shows real DPs.",
                        ),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for item in device.schema.iter().take(18) {
                            let desc = catalog::code_description(lang, &item.code).map(|s| s.to_string()).unwrap_or_else(|| catalog::humanize_code(&item.code));
                            // Keep each chip reasonably short; very long raw code names are
                            // elided so a single chip never overflows the card width.
                            let desc: String = if desc.chars().count() > 34 {
                                let mut short: String = desc.chars().take(33).collect();
                                short.push('…');
                                short
                            } else {
                                desc
                            };
                            widgets::badge(ui, &format!("{} · {}", item.dp, desc), pal.muted, pal.card_alt);
                        }
                        if total > 18 {
                            widgets::badge(ui, &format!("+{}", total - 18), pal.muted, pal.card_alt);
                        }
                    });
                    ui.add_space(6.0);
                    if widgets::ghost_button(ui, &pal, app.tr("Открыть таблицу датапоинтов →", "Open the data point table →")).clicked() {
                        app.tab = DeviceTab::Dps;
                    }
                }
            });

            // ---- Non-fatal cloud errors ----
            if !device.errors.is_empty() {
                ui.add_space(10.0);
                widgets::card(&pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let errs = device.errors.clone();
                    let lang = app.lang;
                    widgets::section_title(ui, &pal, &format!("{} ({})", app.tr("Неполные данные из облака", "Incomplete cloud data"), errs.len()));
                    ui.add_space(4.0);
                    for e in &errs {
                        let field_label = match e.field.as_str() {
                            "dps" => app.tr("Схема DP (getdps)", "DP schema (getdps)").to_string(),
                            "functions" => "getfunctions".to_string(),
                            "properties" => "getproperties".to_string(),
                            "status" => app.tr("Статус (getstatus)", "Status (getstatus)").to_string(),
                            "online" => app.tr("Онлайн-статус", "Online status").to_string(),
                            other => other.to_string(),
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{}: {}", field_label, device_error_text(lang, &e.message, &e.hint)))
                                    .color(pal.muted)
                                    .font(theme::font_regular(12.0)),
                            )
                            .wrap(),
                        );
                    }
                });
            }
        };

        if two_cols {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(col_w);
                    render_left(ui, self);
                });
                ui.add_space(12.0);
                ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(col_w);
                    render_right(ui, self);
                });
            });
        } else {
            render_left(ui, self);
            ui.add_space(10.0);
            render_right(ui, self);
        }
    }
}

fn stat_chip(ui: &mut egui::Ui, pal: &crate::theme::Palette, value: &str, label: &str) {
    Frame::new()
        .fill(pal.card_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).color(pal.text).font(theme::font_bold(17.0)));
                ui.label(RichText::new(label).color(pal.muted).font(theme::font_regular(11.5)));
            });
        });
}

fn app_small_error(ui: &mut egui::Ui, pal: &crate::theme::Palette, text: &str) {
    Frame::new().fill(pal.danger_soft).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(text).color(pal.danger).font(theme::font_regular(12.0))).wrap());
    });
}
