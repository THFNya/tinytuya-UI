//! Top-level layout: top bar, sidebar, device area and toasts.

use crate::catalog;
use crate::i18n::Lang;
use crate::models::*;
use crate::state::*;
use crate::theme;
use crate::update;
use crate::widgets::{self, ToastKind};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

pub mod cloud;
pub mod commands;
pub mod dps;
pub mod exchange;
pub mod onboarding;
pub mod overview;
pub mod raw;
pub mod settings;

impl App {
    pub fn need_onboarding(&self) -> bool {
        !self.demo_mode && !self.has_credentials() && self.cache.devices.is_empty()
    }

    pub fn on_device_selected(&mut self, ctx: &egui::Context, id: &str) {
        if self.selected_device.as_deref() == Some(id) {
            return;
        }
        self.selected_device = Some(id.to_string());
        self.settings.selected_device = id.to_string();
        self.selected_dp = None;
        self.cmd_dp.clear();
        self.cloud_dp.clear();
        self.cmd_editor = ValueEditorState::default();
        self.cloud_editor = ValueEditorState::default();
        self.dp_editor = ValueEditorState::default();
        self.raw_key.clear();
        self.raw_multi_error = None;
        if !self.demo_mode {
            self.ensure_override(id);
        }
        self.save_settings_now();
        let _ = ctx;
    }

    pub fn logo(&self, ui: &mut egui::Ui, size: f32) -> egui::Response {
        if let Some(tex) = &self.logo_tex {
            ui.add(egui::Image::new((tex.id(), egui::vec2(size, size))))
        } else {
            ui.allocate_response(egui::vec2(size, size), egui::Sense::hover())
        }
    }

    pub fn render_loading(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(self.pal.bg).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.32);
                    self.logo(ui, 64.0);
                    ui.add_space(12.0);
                    ui.label(RichText::new("TinyTuya UI").color(self.pal.text).font(theme::font_bold(26.0)));
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let w = 360.0;
                        let pad = ((ui.available_width() - w) / 2.0).max(0.0);
                        ui.add_space(pad);
                        ui.add(egui::Spinner::new().size(18.0).color(self.pal.accent));
                        ui.label(
                            RichText::new(self.tr(
                                "Подготовка Python-окружения и запуск моста tinytuya…",
                                "Preparing the Python runtime and starting the tinytuya bridge…",
                            ))
                            .color(self.pal.muted)
                            .font(theme::font_regular(14.0)),
                        );
                    });
                });
            });
    }

    pub fn render_toasts(&mut self, ctx: &egui::Context) {
        if self.toasts.is_empty() {
            return;
        }
        let pal = self.pal;
        let mut remove: Option<usize> = None;
        egui::Area::new(egui::Id::new("tt_toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                for (i, t) in self.toasts.iter().enumerate() {
                    let (fg, bg, stroke) = match t.kind {
                        ToastKind::Info => (pal.text, pal.panel, pal.border_strong),
                        ToastKind::Success => (pal.success, pal.success_soft, pal.success.gamma_multiply(0.5)),
                        ToastKind::Error => (pal.danger, pal.danger_soft, pal.danger.gamma_multiply(0.5)),
                    };
                    let resp = Frame::new()
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, stroke))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                widgets::status_dot(ui, fg);
                                ui.add(egui::Label::new(RichText::new(&t.text).color(pal.text).font(theme::font_regular(13.0))).wrap());
                                if ui.add(egui::Button::new(RichText::new("×").color(pal.muted)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)).clicked() {
                                    remove = Some(i);
                                }
                            });
                        })
                        .response;
                    let _ = resp;
                    ui.add_space(4.0);
                }
            });
        if let Some(i) = remove {
            self.toasts.remove(i);
        }
    }

    pub fn render_main(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        egui::TopBottomPanel::top("tt_topbar")
            .frame(
                Frame::new()
                    .fill(pal.topbar)
                    .inner_margin(Margin::symmetric(16, 9))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| self.view_topbar(ui));

        egui::SidePanel::left("tt_sidebar")
            .resizable(false)
            .exact_width(320.0)
            .frame(
                Frame::new()
                    .fill(pal.sidebar)
                    .inner_margin(Margin::symmetric(12, 12))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| self.view_sidebar(ui));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.bg).inner_margin(Margin::symmetric(18, 14)))
            .show(ctx, |ui| self.view_device_area(ui));
    }

    fn view_topbar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        ui.horizontal(|ui| {
            ui.set_min_height(38.0);
            self.logo(ui, 34.0);
            ui.add_space(4.0);
            ui.label(RichText::new("TinyTuya UI").color(pal.text).font(theme::font_bold(18.0)));
            ui.add_space(6.0);
            widgets::badge(
                ui,
                &format!("tinytuya {}", self.tinytuya_version()),
                pal.muted,
                pal.card_alt,
            );
            if self.demo_mode {
                widgets::badge(ui, self.tr("Демо", "Demo"), pal.warning, pal.warning_soft);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::secondary_button(ui, &pal, self.tr("Настройки", "Settings"), true).clicked() {
                    self.open_settings(ui.ctx());
                }
                ui.add_space(6.0);
                let theme_label = if self.settings.theme == "dark" { self.tr("Светлая тема", "Light theme") } else { self.tr("Тёмная тема", "Dark theme") };
                if widgets::secondary_button(ui, &pal, theme_label, true).clicked() {
                    self.toggle_theme(ui.ctx());
                }
                ui.add_space(6.0);
                // Language toggle: RU | EN
                Frame::new()
                    .fill(pal.card_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(3, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for lang in [Lang::Ru, Lang::En] {
                                let active = self.lang == lang;
                                let text = if lang == Lang::Ru { "RU" } else { "EN" };
                                let fill = if active { pal.accent } else { Color32::TRANSPARENT };
                                let fg = if active { pal.on_accent } else { pal.muted };
                                let btn = egui::Button::new(RichText::new(text).color(fg).font(theme::font_semibold(12.0)))
                                    .fill(fill)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(egui::vec2(34.0, 26.0));
                                if ui.add(btn).clicked() {
                                    self.set_language(ui.ctx(), lang);
                                }
                            }
                        });
                    });
            });
        });
    }

    fn filtered_device_ids(&self) -> Vec<String> {
        let q = self.search.trim().to_lowercase();
        self.cache
            .devices
            .iter()
            .filter(|d| {
                let kind = self.device_kind(d);
                let group_ok = match self.group_filter {
                    DeviceGroup::All => true,
                    DeviceGroup::Wifi => kind == DeviceKind::Wifi,
                    DeviceGroup::Gateways => kind == DeviceKind::Gateway,
                    DeviceGroup::Zigbee => kind == DeviceKind::ZigbeeSub,
                    DeviceGroup::OtherGateway => kind == DeviceKind::OtherGatewaySub,
                };
                if !group_ok {
                    return false;
                }
                let online = self.online_state(d) == Some(true);
                let pass_filter = match self.filter {
                    DeviceFilter::All => true,
                    DeviceFilter::Online => online,
                    DeviceFilter::Offline => !online,
                };
                if !pass_filter {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {} {} {} {} {} {}",
                    d.name, d.id, d.product_name, d.product_id, d.category, d.mac, d.node_id, d.gateway_id
                )
                .to_lowercase();
                hay.contains(&q)
            })
            .map(|d| d.id.clone())
            .collect()
    }

    fn view_sidebar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        if self.demo_mode {
            Frame::new()
                .fill(pal.warning_soft)
                .stroke(Stroke::new(1.0_f32, pal.warning.gamma_multiply(0.35)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(self.tr("Демо-режим · данные вымышленные", "Demo mode · fictional data")).color(pal.text).font(theme::font_medium(12.5)));
                        if widgets::ghost_button(ui, &pal, self.tr("Выйти", "Exit")).clicked() {
                            self.exit_demo();
                        }
                    });
                });
            ui.add_space(8.0);
        }

        // --- Cloud sync card ---
        widgets::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::status_dot(ui, if self.has_credentials() || self.demo_mode { pal.success } else { pal.faint });
                ui.label(RichText::new(self.tr("Облако Tuya", "Tuya Cloud")).color(pal.text).font(theme::font_semibold(14.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let region = self.settings.credentials.as_ref().map(|c| c.region.to_uppercase()).unwrap_or_else(|| "—".into());
                    widgets::badge(ui, &region, pal.muted, pal.card_alt);
                });
            });
            ui.add_space(2.0);
            if let Some(st) = &self.sync_req {
                let text = if st.total == 0 {
                    self.tr("Получение списка устройств…", "Fetching the device list…").to_string()
                } else {
                    format!("{} {} / {}: {}", self.tr("Обработка", "Processing"), st.index, st.total, if st.current_name.is_empty() { "…" } else { &st.current_name })
                };
                widgets::busy_line(ui, &pal, &text);
                let frac = if st.total > 0 { (st.index as f32 / st.total as f32).clamp(0.0, 1.0) } else { 0.08 };
                ui.add(egui::ProgressBar::new(frac).desired_height(6.0).fill(pal.accent));
            } else {
                let last = if self.cache.fetched_at.is_empty() { self.tr("ещё не синхронизировано", "not synced yet").to_string() } else { format_iso(&self.cache.fetched_at) };
                ui.label(RichText::new(format!("{}: {}", self.tr("Данные облака", "Cloud data"), last)).color(pal.muted).font(theme::font_regular(12.0)));
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let can_sync = self.has_credentials() && !self.demo_mode && self.sync_req.is_none();
                    if widgets::primary_button(ui, &pal, self.tr("Обновить из облака", "Sync from cloud"), can_sync).clicked() {
                        self.start_sync(false);
                    }
                });
                if self.demo_mode {
                    widgets::muted(ui, &pal, self.tr("В демо-режиме синхронизация отключена", "Sync is disabled in demo mode"));
                }
            }
            if let Some(err) = self.sync_error.clone() {
                ui.add_space(6.0);
                let t = crate::i18n::describe_bridge_error(self.lang, &err);
                Frame::new().fill(pal.danger_soft).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t.title).color(pal.danger).font(theme::font_semibold(12.5)));
                    ui.add(egui::Label::new(RichText::new(t.message).color(pal.text).font(theme::font_regular(12.0))).wrap());
                    if let Some(h) = t.hint {
                        ui.add(egui::Label::new(RichText::new(h).color(pal.muted).font(theme::font_regular(11.5))).wrap());
                    }
                });
            }
        });
        ui.add_space(8.0);

        // --- Search + filters ---
        let search_hint = self.tr("Поиск по имени, ID, продукту…", "Search by name, ID, product…");
        let resp = widgets::text_input(ui, &mut self.search, search_hint, false, ui.available_width());
        let _ = resp;
        ui.add_space(2.0);
        let total = self.cache.devices.len();
        let mut wifi_count = 0usize;
        let mut gateway_count = 0usize;
        let mut zigbee_count = 0usize;
        let mut other_count = 0usize;
        for d in &self.cache.devices {
            match self.device_kind(d) {
                DeviceKind::Wifi => wifi_count += 1,
                DeviceKind::Gateway => gateway_count += 1,
                DeviceKind::ZigbeeSub => zigbee_count += 1,
                DeviceKind::OtherGatewaySub => other_count += 1,
            }
        }
        // Group switch: regular Wi-Fi devices, gateways (Zigbee / IR / RF hubs),
        // Zigbee sub-devices and other gateway children (virtual IR/RF devices).
        ui.horizontal(|ui| {
            for (g, label) in [
                (DeviceGroup::All, format!("{} {}", self.tr("Все", "All"), total)),
                (DeviceGroup::Wifi, format!("Wi-Fi {}", wifi_count)),
                (DeviceGroup::Gateways, format!("{} {}", self.tr("Шлюзы", "Gateways"), gateway_count)),
            ] {
                if widgets::tab_button(ui, &pal, &label, self.group_filter == g).clicked() {
                    self.group_filter = g;
                }
            }
        });
        ui.horizontal(|ui| {
            for (g, label) in [
                (DeviceGroup::Zigbee, format!("Zigbee {}", zigbee_count)),
                (DeviceGroup::OtherGateway, format!("{} {}", self.tr("Другое", "Other"), other_count)),
            ] {
                if widgets::tab_button(ui, &pal, &label, self.group_filter == g).clicked() {
                    self.group_filter = g;
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let online_count = self.cache.devices.iter().filter(|d| self.online_state(d) == Some(true)).count();
            let offline_count = total.saturating_sub(online_count);
            for (f, label) in [
                (DeviceFilter::All, format!("{} {}", self.tr("Все", "All"), total)),
                (DeviceFilter::Online, format!("{} {}", self.tr("В сети", "Online"), online_count)),
                (DeviceFilter::Offline, format!("{} {}", self.tr("Не в сети", "Offline"), offline_count)),
            ] {
                if widgets::tab_button(ui, &pal, &label, self.filter == f).clicked() {
                    self.filter = f;
                }
            }
        });
        if widgets::ghost_button(ui, &pal, self.tr("Найти устройства в локальной сети", "Discover devices on LAN")).clicked() {
            self.start_discover(None);
        }
        if self.discover_req.is_some() {
            widgets::busy_line(ui, &pal, self.tr("Поиск в локальной сети (UDP, ~5 с)…", "Scanning the LAN (UDP, ~5 s)…"));
        }
        ui.add_space(4.0);

        // --- Devices list, split into 4 groups ---
        let ids = self.filtered_device_ids();
        let mut wifi_ids: Vec<String> = Vec::new();
        let mut gateway_ids: Vec<String> = Vec::new();
        let mut zigbee_ids: Vec<String> = Vec::new();
        let mut other_ids: Vec<String> = Vec::new();
        for id in &ids {
            if let Some(d) = self.find_device(id) {
                match self.device_kind(d) {
                    DeviceKind::Wifi => wifi_ids.push(id.clone()),
                    DeviceKind::Gateway => gateway_ids.push(id.clone()),
                    DeviceKind::ZigbeeSub => zigbee_ids.push(id.clone()),
                    DeviceKind::OtherGatewaySub => other_ids.push(id.clone()),
                }
            }
        }
        let show_headers = self.group_filter == DeviceGroup::All;
        let t_wifi = if show_headers && !wifi_ids.is_empty() {
            Some(format!("{} · {}", self.tr("Wi-Fi устройства", "Wi-Fi devices"), wifi_ids.len()))
        } else {
            None
        };
        let t_gateways = if show_headers && !gateway_ids.is_empty() {
            Some(format!(
                "{} · {} ({})",
                self.tr("Шлюзы", "Gateways"),
                gateway_ids.len(),
                self.tr("Zigbee / IR / RF", "Zigbee / IR / RF")
            ))
        } else {
            None
        };
        let t_zigbee = if show_headers && !zigbee_ids.is_empty() {
            Some(format!(
                "{} · {}",
                self.tr("Zigbee sub-устройства (через шлюз)", "Zigbee sub-devices (via gateway)"),
                zigbee_ids.len()
            ))
        } else {
            None
        };
        let t_other = if show_headers && !other_ids.is_empty() {
            Some(format!(
                "{} · {}",
                self.tr("Другое через шлюз (IR/RF, виртуальные)", "Other via gateway (IR/RF, virtual)"),
                other_ids.len()
            ))
        } else {
            None
        };
        let sections: Vec<(Option<String>, Vec<String>)> = match self.group_filter {
            DeviceGroup::All => vec![
                (t_wifi, wifi_ids),
                (t_gateways, gateway_ids),
                (t_zigbee, zigbee_ids),
                (t_other, other_ids),
            ]
            .into_iter()
            .filter(|(_, list)| !list.is_empty())
            .collect(),
            DeviceGroup::Wifi => vec![(None, wifi_ids)],
            DeviceGroup::Gateways => vec![(None, gateway_ids)],
            DeviceGroup::Zigbee => vec![(None, zigbee_ids)],
            DeviceGroup::OtherGateway => vec![(None, other_ids)],
        };
        let footer_h = 40.0;
        let list_h = (ui.available_height() - footer_h).max(140.0);
        egui::ScrollArea::vertical()
            .id_salt("device_list_scroll")
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if ids.is_empty() {
                    ui.add_space(16.0);
                    let text = if self.cache.devices.is_empty() {
                        self.tr("Устройств пока нет. Нажмите «Обновить из облака».", "No devices yet. Click “Sync from cloud”.")
                    } else if self.group_filter == DeviceGroup::Zigbee && zigbee_count == 0 {
                        self.tr(
                            "Zigbee sub-устройств нет: облако не вернуло дочерних Zigbee-устройств.",
                            "No Zigbee sub-devices: the cloud returned no Zigbee child devices.",
                        )
                    } else if self.group_filter == DeviceGroup::OtherGateway && other_count == 0 {
                        self.tr(
                            "Других устройств через шлюз нет: виртуальные IR/RF-устройства (кондиционеры, ТВ и т. п.) не найдены.",
                            "No other gateway devices: no virtual IR/RF devices (air conditioners, TVs, etc.) were found.",
                        )
                    } else if self.group_filter == DeviceGroup::Gateways && gateway_count == 0 {
                        self.tr("Шлюзов нет: облако не вернуло шлюзов или IR/RF-пультов.", "No gateways: the cloud returned no hubs or IR/RF remotes.")
                    } else {
                        self.tr("Ничего не найдено по фильтру", "Nothing matches the filter")
                    };
                    ui.add(egui::Label::new(RichText::new(text).color(pal.muted).font(theme::font_regular(13.0))).wrap());
                }
                let reachable = self.tr("локально: в сети", "local: reachable").to_string();
                let unreachable = self.tr("локально: не отвечает", "local: unreachable").to_string();
                let gw_reachable = self.tr("через шлюз: в сети", "via gateway: reachable").to_string();
                let gw_unreachable = self.tr("через шлюз: не отвечает", "via gateway: unreachable").to_string();
                for (section_title, section_ids) in &sections {
                    if let Some(title) = section_title {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(2.0);
                            ui.label(RichText::new(title).color(pal.muted).font(theme::font_semibold(11.5)));
                        });
                        ui.add_space(2.0);
                    }
                    for id in section_ids {
                        let (name, subtitle, online, badge_text, badge_fg, badge_bg, local_ok, via_gw) = match self.find_device(id) {
                            Some(d) => {
                                let kind = self.device_kind(d);
                                let base = if !d.product_name.is_empty() {
                                    format!("{} · {}", d.product_name, catalog::category_label(self.lang, &d.category))
                                } else {
                                    catalog::category_label(self.lang, &d.category)
                                };
                                let children = self.gateway_children_count(d);
                                let subtitle = match kind {
                                    DeviceKind::Gateway => {
                                        let role = self.gateway_role_label(d);
                                        if children > 0 {
                                            format!("{} · {} {}", base, role, children)
                                        } else {
                                            format!("{} · {}", base, role)
                                        }
                                    }
                                    DeviceKind::ZigbeeSub => format!("{} · {}", self.tr("Zigbee", "Zigbee"), base),
                                    DeviceKind::OtherGatewaySub => format!("{} · {}", self.tr("Виртуальное (IR/RF)", "Virtual (IR/RF)"), base),
                                    DeviceKind::Wifi => base,
                                };
                                let version = if d.version.is_empty() { "?".to_string() } else { d.version.clone() };
                                let (badge_text, badge_fg, badge_bg) = match kind {
                                    DeviceKind::Gateway => (self.tr("Шлюз", "Gateway").to_string(), pal.accent, pal.accent_soft),
                                    DeviceKind::ZigbeeSub => ("Zigbee".to_string(), pal.warning, pal.warning_soft),
                                    DeviceKind::OtherGatewaySub => (self.tr("Через шлюз", "Via gateway").to_string(), pal.muted, pal.card_alt),
                                    DeviceKind::Wifi => (format!("v{version}"), pal.muted, pal.card_alt),
                                };
                                let snap = self.cache.local_snapshots.get(id);
                                (
                                    if d.name.trim().is_empty() { self.tr("(без названия)", "(unnamed)").to_string() } else { d.name.clone() },
                                    subtitle,
                                    self.online_state(d),
                                    badge_text,
                                    badge_fg,
                                    badge_bg,
                                    snap.map(|s| s.ok),
                                    d.via_gateway(),
                                )
                            }
                            None => continue,
                        };
                        let selected = self.selected_device.as_deref() == Some(id.as_str());
                        let item_h = if local_ok.is_some() { 78.0 } else { 58.0 };
                        let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), item_h));
                        // Determine hover from the pointer position before painting: the
                        // background is drawn first, so hover highlighting can never cover
                        // the device name or badges.
                        let hovered = ui.rect_contains_pointer(rect);
                        let bg = if selected {
                            pal.accent_soft
                        } else if hovered {
                            pal.card_alt
                        } else {
                            Color32::TRANSPARENT
                        };
                        if bg != Color32::TRANSPARENT {
                            ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
                        }
                        if selected {
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(10),
                                Stroke::new(1.0_f32, pal.accent.gamma_multiply(0.55)),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let inner = rect.shrink2(egui::vec2(10.0, 8.0));
                        let inner_w = inner.width();
                        let badge_w = ui
                            .painter()
                            .layout_no_wrap(badge_text.clone(), theme::font_medium(11.5), pal.muted)
                            .size()
                            .x
                            + 18.0
                            + 10.0;
                        let name_w = (inner_w - 10.0 - 6.0 - badge_w - 8.0).max(50.0);
                        // Every row gets an explicit rectangle: this keeps the three lines
                        // inside the card border and left-aligns text of different lengths.
                        let row1 = egui::Rect::from_min_size(inner.min, egui::vec2(inner_w, 22.0));
                        let row2 = egui::Rect::from_min_size(egui::pos2(inner.left() + 16.0, inner.top() + 24.0), egui::vec2((inner_w - 16.0).max(40.0), 18.0));
                        let row3 = egui::Rect::from_min_size(egui::pos2(inner.left() + 16.0, inner.top() + 44.0), egui::vec2((inner_w - 16.0).max(40.0), 16.0));
                        ui.push_id(("dev_item", id), |ui| {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(row1).layout(Layout::left_to_right(Align::Center)), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let color = match online {
                                    Some(true) => pal.success,
                                    Some(false) => pal.faint,
                                    None => pal.warning,
                                };
                                widgets::status_dot(ui, color);
                                widgets::cell_label(ui, name_w, 20.0, RichText::new(&name).color(pal.text).font(theme::font_medium(13.5)));
                                widgets::badge(ui, &badge_text, badge_fg, badge_bg);
                            });
                            ui.scope_builder(egui::UiBuilder::new().max_rect(row2).layout(Layout::left_to_right(Align::Center)), |ui| {
                                widgets::cell_label(
                                    ui,
                                    row2.width(),
                                    18.0,
                                    RichText::new(&subtitle).color(pal.muted).font(theme::font_regular(11.5)),
                                );
                            });
                            if let Some(lok) = local_ok {
                                ui.scope_builder(egui::UiBuilder::new().max_rect(row3).layout(Layout::left_to_right(Align::Center)), |ui| {
                                    let (text, col) = if lok {
                                        (if via_gw { gw_reachable.as_str() } else { reachable.as_str() }, pal.success)
                                    } else {
                                        (if via_gw { gw_unreachable.as_str() } else { unreachable.as_str() }, pal.danger)
                                    };
                                    ui.label(RichText::new(text).color(col).font(theme::font_regular(11.0)));
                                });
                            }
                        });
                        // Register the click target after the labels so it sits on top of
                        // them and receives clicks reliably.
                        let resp = ui.interact(rect, ui.make_persistent_id(("dev_item_click", id)), egui::Sense::click());
                        if resp.clicked() {
                            self.on_device_selected(ui.ctx(), id);
                        }
                        ui.add_space(4.0);
                    }
                }
            });

        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Python {} · bridge {}", self.bridge_info.as_ref().map(|i| i.python_version.as_str()).unwrap_or("—"), self.bridge_info.as_ref().map(|i| i.bridge_version.as_str()).unwrap_or("—")))
                        .color(pal.faint)
                        .font(theme::font_regular(11.0)),
                );
            });
        });
    }

    fn view_device_area(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        if self.sync_req.is_some() && self.cache.devices.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.28);
                ui.add(egui::Spinner::new().size(30.0).color(pal.accent));
                ui.add_space(12.0);
                ui.label(RichText::new(self.tr("Загружаем данные из облака Tuya…", "Loading data from Tuya Cloud…")).color(pal.text).font(theme::font_semibold(17.0)));
                if let Some(st) = &self.sync_req {
                    let text = if st.total == 0 {
                        self.tr("Получаем список устройств", "Fetching the device list").to_string()
                    } else {
                        format!("{} {} / {} · {}", self.tr("Устройство", "Device"), st.index, st.total, st.current_name)
                    };
                    ui.label(RichText::new(text).color(pal.muted).font(theme::font_regular(13.0)));
                }
                ui.add_space(10.0);
                if !self.sync_error.is_none() {
                    // Error while syncing with no devices on screen.
                }
            });
            if let Some(err) = self.sync_error.clone() {
                // handled by onboarding/next frame; still show details
                let t = crate::i18n::describe_bridge_error(self.lang, &err);
                let _ = t;
            }
            return;
        }

        if self.cache.devices.is_empty() {
            let error = self.sync_error.clone();
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.16);
                let w = 720.0_f32.min(ui.available_width());
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), Layout::top_down(Align::Center), |ui| {
                    let (heading, description) = if error.is_some() {
                        (
                            self.tr("Не удалось загрузить устройства", "Could not load devices"),
                            self.tr(
                                "Проверьте API Access ID, API Access Secret и регион (он должен совпадать с Data Center проекта в Tuya IoT Platform), затем повторите синхронизацию.",
                                "Check the API Access ID, API Access Secret and region (it must match the project data center in Tuya IoT Platform), then retry the sync.",
                            ),
                        )
                    } else {
                        (
                            self.tr("Устройства не найдены", "No devices found"),
                            self.tr(
                                "В привязанном аккаунте Tuya нет устройств, либо у проекта нет прав на их чтение. Проверьте привязку приложения в Tuya IoT Platform (Devices → Link App Account) и повторите синхронизацию.",
                                "The linked Tuya account has no devices, or the project cannot read them. Check the app linkage in Tuya IoT Platform (Devices → Link App Account) and sync again.",
                            ),
                        )
                    };
                    ui.label(RichText::new(heading).color(pal.text).font(theme::font_bold(22.0)));
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(RichText::new(description).color(pal.muted).font(theme::font_regular(14.0))).wrap(),
                    );
                    if let Some(err) = &error {
                        ui.add_space(12.0);
                        let t = crate::i18n::describe_bridge_error(self.lang, err);
                        widgets::error_box(ui, &pal, &t.title, &t.message, t.hint.as_deref());
                        if let Some(details) = &err.details {
                            ui.add_space(4.0);
                            let details_text = crate::exports::pretty_json(details);
                            ui.collapsing(self.tr("Подробности ответа облака", "Cloud response details"), |ui| {
                                commands::code_block(ui, &pal, &details_text, 8);
                            });
                        }
                        let _ = &error;
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        let total_buttons = 220.0;
                        ui.add_space(((ui.available_width() - total_buttons) / 2.0).max(0.0));
                        if widgets::primary_button(ui, &pal, self.tr("Повторить синхронизацию", "Retry sync"), self.has_credentials() && self.sync_req.is_none()).clicked() {
                            self.start_sync(false);
                        }
                        if widgets::secondary_button(ui, &pal, self.tr("Ключи и настройки", "Credentials & settings"), true).clicked() {
                            self.open_settings(ui.ctx());
                        }
                    });
                });
            });
            return;
        }

        let Some(device_id) = self.selected_device.clone() else { return };
        let Some(device) = self.find_device(&device_id).cloned() else { return };
        let snapshot = self.cache.local_snapshots.get(&device_id).cloned();

        // Device header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(device.display_name()).color(pal.text).font(theme::font_bold(22.0))).truncate());
                    let lan_missing_at = self.cache.lan_missing.get(&device_id).cloned();
                    match self.online_state(&device) {
                        Some(true) => {
                            widgets::badge(ui, self.tr("В сети · облако", "Online · cloud"), pal.success, pal.success_soft);
                        }
                        Some(false) if lan_missing_at.is_some() => {
                            let r = widgets::badge(
                                ui,
                                self.tr("Не в сети · не найден в LAN", "Offline · not found on LAN"),
                                pal.danger,
                                pal.danger_soft,
                            );
                            let at = lan_missing_at.unwrap_or_default();
                            r.on_hover_text(format!(
                                "{} {}",
                                self.tr(
                                    "При последнем поиске в локальной сети устройство не ответило:",
                                    "The device did not answer the last LAN discovery at:",
                                ),
                                at
                            ));
                        }
                        Some(false) => {
                            widgets::badge(ui, self.tr("Не в сети · облако", "Offline · cloud"), pal.muted, pal.card_alt);
                        }
                        None => {
                            widgets::badge(ui, self.tr("Статус сети неизвестен", "Network status unknown"), pal.warning, pal.warning_soft);
                        }
                    }
                    let device_kind = self.device_kind(&device);
                    if let Some(snap) = &snapshot {
                        if snap.ok {
                            let text = if device.via_gateway() {
                                self.tr("Отвечает через шлюз", "Reachable via gateway")
                            } else {
                                self.tr("Отвечает локально", "Reachable locally")
                            };
                            widgets::badge(ui, text, pal.success, pal.success_soft);
                        } else {
                            let text = if device.via_gateway() {
                                self.tr("Через шлюз не отвечает", "Unreachable via gateway")
                            } else {
                                self.tr("Локально не отвечает", "Unreachable locally")
                            };
                            widgets::badge(ui, text, pal.danger, pal.danger_soft);
                        }
                    }
                    match device_kind {
                        DeviceKind::Gateway => {
                            let role = self.gateway_role_label(&device);
                            let children = self.gateway_children_count(&device);
                            let text = if children > 0 {
                                format!("{role} · {children}")
                            } else {
                                role
                            };
                            widgets::badge(ui, &text, pal.accent, pal.accent_soft);
                        }
                        DeviceKind::ZigbeeSub => {
                            widgets::badge(ui, self.tr("Zigbee · sub-устройство", "Zigbee · sub-device"), pal.warning, pal.warning_soft);
                        }
                        DeviceKind::OtherGatewaySub => {
                            widgets::badge(ui, self.tr("Через шлюз · виртуальное", "Via gateway · virtual"), pal.accent, pal.accent_soft);
                        }
                        DeviceKind::Wifi => {}
                    }
                });
                ui.horizontal(|ui| {
                    widgets::mono(ui, &pal, &device.id);
                    widgets::copy_button(ui, &pal, &device.id, self.tr("Копировать ID", "Copy ID"));
                    ui.label(RichText::new(format!("· {} · v{}", if device.product_name.is_empty() { self.tr("без продукта", "no product") } else { &device.product_name }, if device.version.is_empty() { "?" } else { &device.version })).color(pal.muted).font(theme::font_regular(12.5)));
                });
            });
        });
        ui.add_space(6.0);

        // Action row
        let local_busy = self.local_req.as_ref().map(|p| p.device_id == device_id).unwrap_or(false);
        let any_local_busy = self.local_req.is_some();
        let refreshing = self.refresh_reqs.values().any(|v| v == &device_id);
        let syncing = self.sync_req.is_some();
        let via_gw = device.via_gateway();
        ui.horizontal_wrapped(|ui| {
            let poll_label = if local_busy && self.local_req.as_ref().map(|p| p.action == "status").unwrap_or(false) {
                if via_gw {
                    self.tr("Опрос через шлюз…", "Polling via gateway…").to_string()
                } else {
                    self.tr("Опрос устройства…", "Polling the device…").to_string()
                }
            } else if via_gw {
                self.tr("Опросить через шлюз", "Poll via gateway").to_string()
            } else {
                self.tr("Опросить локально", "Poll locally").to_string()
            };
            if widgets::primary_button(ui, &pal, &poll_label, !any_local_busy).clicked() {
                self.start_local_status(&device_id);
            }
            let refresh_label = if refreshing { self.tr("Обновление…", "Refreshing…").to_string() } else { self.tr("Обновить из облака", "Refresh from cloud").to_string() };
            if widgets::secondary_button(ui, &pal, &refresh_label, !refreshing && self.has_credentials() && !self.demo_mode).clicked() {
                self.start_refresh_device(&device_id);
            }
            // "Find on LAN" only makes sense for Wi-Fi devices with their own IP;
            // gateway children are reached through their gateway.
            if !via_gw {
                let finding = self.find_req.as_ref().map(|p| p.device_id == device_id).unwrap_or(false);
                let find_label = if finding { self.tr("Поиск в сети…", "Searching LAN…").to_string() } else { self.tr("Найти в сети", "Find on LAN").to_string() };
                if widgets::secondary_button(ui, &pal, &find_label, self.discover_req.is_none() && self.find_req.is_none()).clicked() {
                    self.start_discover(Some(device_id.clone()));
                }
            }
            if widgets::secondary_button(ui, &pal, self.tr("Копировать JSON", "Copy JSON"), true).clicked() {
                let ov = self.cache.overrides.get(&device_id);
                let json = crate::exports::device_short_json(&device, snapshot.as_ref(), ov);
                self.copy_text(ui.ctx(), &json);
            }
            if widgets::secondary_button(ui, &pal, self.tr("Сохранить JSON", "Save JSON"), true).clicked() {
                self.save_device_json(&device, snapshot.as_ref());
            }
            if widgets::secondary_button(ui, &pal, self.tr("Сохранить TXT", "Save TXT"), true).clicked() {
                self.save_device_txt(&device, snapshot.as_ref());
            }
        });
        if via_gw && !self.demo_mode {
            if let Some(msg) = self.gateway_child_not_ready_message(&device) {
                ui.add_space(6.0);
                widgets::error_box(
                    ui,
                    &pal,
                    self.tr("Устройство через шлюз недоступно для локальных команд", "The gateway child cannot be controlled locally yet"),
                    &msg,
                    None,
                );
            }
        }
        if let Some(p) = &self.local_req {
            if p.device_id == device_id {
                ui.add_space(4.0);
                let via = if via_gw { self.tr("через шлюз", "via gateway") } else { "" };
                let text = if via.is_empty() {
                    format!("{}: {}…", self.tr("Локальная операция", "Local operation"), crate::i18n::action_label(self.lang, &p.action))
                } else {
                    format!("{} ({}): {}…", self.tr("Локальная операция", "Local operation"), via, crate::i18n::action_label(self.lang, &p.action))
                };
                widgets::busy_line(ui, &pal, &text);
            }
        } else if syncing {
            ui.add_space(4.0);
            widgets::busy_line(ui, &pal, self.tr("Идёт синхронизация с облаком…", "Cloud sync is running…"));
        }
        if let Some(dev_err) = self.refresh_errors.get(&device_id).cloned() {
            ui.add_space(6.0);
            widgets::error_box(ui, &pal, self.tr("Не удалось обновить устройство из облака", "Failed to refresh the device from the cloud"), &dev_err, None);
        }
        ui.add_space(8.0);

        // Tabs
        ui.horizontal(|ui| {
            let exchange_count: usize = self.sessions.get(&device_id).map(|v| v.len()).unwrap_or(0);
            let tabs = [
                (DeviceTab::Overview, self.tr("Обзор", "Overview").to_string()),
                (DeviceTab::Dps, format!("{} ({})", self.tr("Датапоинты", "Data points"), device.schema.len())),
                (DeviceTab::Commands, self.tr("Управление", "Control").to_string()),
                (DeviceTab::Exchange, format!("{} ({})", self.tr("Обмен", "Exchange"), exchange_count)),
                (DeviceTab::Cloud, self.tr("Облако", "Cloud").to_string()),
                (DeviceTab::Raw, "JSON".to_string()),
            ];
            for (tab, label) in tabs {
                if widgets::tab_button(ui, &pal, &label, self.tab == tab).clicked() {
                    self.tab = tab;
                    if tab == DeviceTab::Raw {
                        self.raw_key.clear();
                    }
                }
            }
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        let pal = self.pal;
        egui::ScrollArea::vertical()
            .id_salt(("device_tab_scroll", device_id.as_str(), self.tab as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.tab {
                    DeviceTab::Overview => self.view_tab_overview(ui, &device, snapshot.as_ref()),
                    DeviceTab::Dps => self.view_tab_dps(ui, &device, snapshot.as_ref()),
                    DeviceTab::Commands => self.view_tab_commands(ui, &device, snapshot.as_ref()),
                    DeviceTab::Exchange => self.view_tab_exchange(ui, &device),
                    DeviceTab::Cloud => self.view_tab_cloud(ui, &device),
                    DeviceTab::Raw => self.view_tab_raw(ui, &device, snapshot.as_ref()),
                }
                ui.add_space(24.0);
            });
        let _ = pal;
    }

    pub fn save_device_json(&mut self, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let default_name = format!("{}.json", safe_file_stem(&device.name, &device.id));
        let text = crate::exports::device_export_json(device, snapshot, update::APP_CURRENT_VERSION);
        self.save_with_dialog(&default_name, "JSON", "json", &text);
    }

    pub fn save_device_txt(&mut self, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) {
        let default_name = format!("{}.txt", safe_file_stem(&device.name, &device.id));
        let ov = self.cache.overrides.get(&device.id);
        let text = crate::exports::device_text(self.lang, device, snapshot, ov);
        self.save_with_dialog(&default_name, self.tr("Текстовый файл", "Text file"), "txt", &text);
    }

    pub fn save_with_dialog(&mut self, default_name: &str, filter_label: &str, ext: &str, text: &str) {
        if let Some(path) = crate::platform::save_file_dialog(default_name, filter_label, ext) {
            match crate::platform::write_text_file(&path, text) {
                Ok(()) => self.toast(format!("{}: {}", self.tr("Сохранено", "Saved"), path.display()), ToastKind::Success),
                Err(e) => self.toast(e, ToastKind::Error),
            }
        }
    }
}

pub fn format_iso(iso: &str) -> String {
    // "2026-12-29T08:10:00Z" -> "2026-12-29 08:10 UTC" (keep it short and predictable)
    if iso.len() >= 16 && iso.contains('T') {
        let date = &iso[..10];
        let time = &iso[11..16];
        let suffix = if iso.ends_with('Z') { " UTC" } else { "" };
        format!("{date} {time}{suffix}")
    } else if iso.is_empty() {
        "—".to_string()
    } else {
        iso.to_string()
    }
}

pub fn safe_file_stem(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        format!("device-{}", &fallback[..fallback.len().min(8)])
    } else {
        trimmed.chars().take(48).collect()
    }
}
