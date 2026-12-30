//! First-run onboarding, loading and bridge problem screens.

use crate::config;
use crate::i18n::{describe_bridge_error, Lang};
use crate::state::*;
use crate::theme;
use crate::update;
use crate::widgets::{self, ToastKind};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText};

impl App {
    pub fn view_bridge_problem(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let err_text = self
            .runtime_error
            .clone()
            .or_else(|| self.bridge_error.clone())
            .unwrap_or_else(|| "Unknown startup error".to_string());
        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.bg).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.18);
                    ui.allocate_ui_with_layout(egui::vec2(640.0, 0.0), Layout::top_down(Align::Center), |ui| {
                        widgets::card(&pal).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(self.tr("Не удалось запустить окружение tinytuya", "Failed to start the tinytuya runtime")).color(pal.text).font(theme::font_bold(19.0)));
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(self.tr(
                                        "Приложение не смогло подготовить встроенный Python или запустить мост tinytuya. Проверьте, что рядом с TinyTuyaUI.exe есть components.zip, и посмотрите журнал.",
                                        "The app could not prepare the embedded Python runtime or start the tinytuya bridge. Make sure components.zip is next to TinyTuyaUI.exe and check the log.",
                                    ))
                                    .color(pal.muted)
                                    .font(theme::font_regular(13.5)),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            widgets::error_box(ui, &pal, self.tr("Подробности", "Details"), &err_text, None);
                            if !self.bridge_stderr_tail.is_empty() {
                                ui.add_space(6.0);
                                ui.collapsing(self.tr("Последние строки журнала моста", "Recent bridge log lines"), |ui| {
                                    for line in self.bridge_stderr_tail.iter().rev().take(12).collect::<Vec<_>>().into_iter().rev() {
                                        ui.add(egui::Label::new(RichText::new(line).color(pal.muted).font(theme::font_mono(11.5))).wrap());
                                    }
                                });
                            }
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if widgets::primary_button(ui, &pal, self.tr("Повторить запуск", "Retry"), true).clicked() {
                                    self.bridge_error = None;
                                    self.overlay_rollback_tried = false;
                                    self.start_bridge_and_ping();
                                }
                                if widgets::secondary_button(ui, &pal, self.tr("Открыть папку логов", "Open logs folder"), true).clicked() {
                                    config::open_folder(&self.paths.logs_dir());
                                }
                                if widgets::secondary_button(ui, &pal, self.tr("Открыть папку данных", "Open data folder"), true).clicked() {
                                    config::open_folder(&self.paths.data_dir);
                                }
                            });
                        });
                    });
                });
            });
    }

    fn onboarding_language_theme_row(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let theme_label = if self.settings.theme == "dark" { self.tr("Светлая тема", "Light theme") } else { self.tr("Тёмная тема", "Dark theme") };
                if widgets::ghost_button(ui, &pal, theme_label).clicked() {
                    self.toggle_theme(ui.ctx());
                }
                for lang in [Lang::Ru, Lang::En] {
                    let text = if lang == Lang::Ru { "RU" } else { "EN" };
                    if lang == self.lang {
                        widgets::badge(ui, text, pal.accent, pal.accent_soft);
                    } else if widgets::ghost_button(ui, &pal, text).clicked() {
                        self.set_language(ui.ctx(), lang);
                    }
                }
            });
        });
    }

    pub fn view_onboarding(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.bg).inner_margin(Margin::symmetric(20, 14)))
            .show(ctx, |ui| {
                // Decorative soft shapes in the background.
                let rect = ui.max_rect();
                ui.painter().circle_filled(rect.right_top() + egui::vec2(-120.0, 130.0), 220.0, pal.accent_soft.gamma_multiply(0.55));
                ui.painter().circle_filled(rect.left_bottom() + egui::vec2(80.0, -60.0), 180.0, pal.accent_soft.gamma_multiply(0.35));

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.onboarding_language_theme_row(ui);

                    let card_w = 640.0_f32.min(ui.available_width());
                    let pad = ((ui.available_width() - card_w) / 2.0).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.allocate_ui_with_layout(egui::vec2(card_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                            // Header
                            ui.horizontal(|ui| {
                                self.logo(ui, 52.0);
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new("TinyTuya UI").color(pal.text).font(theme::font_bold(26.0)));
                                    ui.label(
                                        RichText::new(self.tr(
                                            "Понятный интерфейс к tinytuya: ключи, схема датапоинтов, локальные команды и журнал обмена",
                                            "A clear desktop shell for tinytuya: keys, DP schema, local commands and exchange log",
                                        ))
                                        .color(pal.muted)
                                        .font(theme::font_regular(13.0)),
                                    );
                                });
                            });
                            ui.add_space(8.0);

                            // Feature strip
                            widgets::accent_soft_card(&pal).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let features = [
                                    (self.tr("Авторизация в Tuya Cloud один раз", "Sign in to Tuya Cloud once"), self.tr("Ключи доступа и API Secret сохраняются локально (секрет шифруется Windows DPAPI).", "Credentials are stored locally (the API secret is protected with Windows DPAPI).")),
                                    (self.tr("Local Key и все датапоинты", "Local key and all data points"), self.tr("Схема DP из облака с расшифровкой кодов, типов, диапазонов и текущих значений.", "Cloud DP schema with decoded codes, types, ranges and current values.")),
                                    (self.tr("Локальные команды и журнал обмена", "Local commands and exchange log"), self.tr("Отправка значений по LAN, ответ устройства и покадровый лог протокола.", "Send values over LAN, inspect the response and the frame-by-frame protocol log.")),
                                ];
                                for (title, text) in features {
                                    ui.horizontal(|ui| {
                                        widgets::status_dot(ui, pal.accent);
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(title).color(pal.text).font(theme::font_semibold(13.0)));
                                            ui.add(egui::Label::new(RichText::new(text).color(pal.muted).font(theme::font_regular(12.0))).wrap());
                                        });
                                    });
                                    ui.add_space(1.0);
                                }
                            });
                            ui.add_space(8.0);

                            // Form card
                            widgets::card(&pal).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(self.tr("Подключение к Tuya IoT Platform", "Connect to Tuya IoT Platform")).color(pal.text).font(theme::font_semibold(16.0)));
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(self.tr(
                                            "Введите данные облачного проекта один раз — приложение запомнит их и будет автоматически получать токен при следующих запусках.",
                                            "Enter your cloud project credentials once — the app remembers them and obtains access tokens automatically on later launches.",
                                        ))
                                        .color(pal.muted)
                                        .font(theme::font_regular(12.5)),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);

                                let full = ui.available_width();
                                let show_label = self.tr("Показать", "Show");
                                let device_hint = self.tr("можно оставить пустым", "can be left empty");
                                let region_text = region_label(&self.form_region, self.lang);
                                egui::Grid::new("onboarding_form")
                                    .num_columns(1)
                                    .spacing([8.0, 5.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(self.tr("Регион данных (Data Center)", "Data center region")).color(pal.muted).font(theme::font_medium(12.5)));
                                        ui.end_row();
                                        egui::ComboBox::from_id_salt("onb_region")
                                            .selected_text(region_text)
                                            .width(full)
                                            .show_ui(ui, |ui| {
                                                for r in REGIONS {
                                                    ui.selectable_value(&mut self.form_region, r.0.to_string(), r.1.text(self.lang));
                                                }
                                            });
                                        ui.end_row();

                                        ui.label(RichText::new("API Access ID").color(pal.muted).font(theme::font_medium(12.5)));
                                        ui.end_row();
                                        widgets::text_input(ui, &mut self.form_key, "xxxxxxxxxxxxxxxxxxxx", false, full);
                                        ui.end_row();

                                        ui.label(RichText::new("API Access Secret").color(pal.muted).font(theme::font_medium(12.5)));
                                        ui.end_row();
                                        ui.horizontal(|ui| {
                                            let w = (full - 150.0).max(180.0);
                                            widgets::text_input(ui, &mut self.form_secret, "••••••••••••••••••••••••••••••••", !self.form_show_secret, w);
                                            ui.checkbox(&mut self.form_show_secret, RichText::new(show_label).font(theme::font_regular(12.5)));
                                        });
                                        ui.end_row();

                                        ui.label(RichText::new(self.tr("Device ID любого устройства (необязательно)", "Any device ID (optional)")).color(pal.muted).font(theme::font_medium(12.5)));
                                        ui.end_row();
                                        widgets::text_input(ui, &mut self.form_device_id, device_hint, false, full);
                                        ui.end_row();
                                    });
                                ui.add_space(2.0);
                                widgets::muted(
                                    ui,
                                    &pal,
                                    self.tr(
                                        "Device ID помогает tinytuya быстрее найти пользователя и все его устройства. Если оставить поле пустым, используется общий список associated-users.",
                                        "A device ID helps tinytuya resolve your user and all devices faster. When empty, the associated-users endpoint is used.",
                                    ),
                                );
                                ui.add_space(4.0);

                                if let Some(err) = &self.form_error.clone() {
                                    let t = describe_bridge_error(self.lang, err);
                                    widgets::error_box(ui, &pal, &t.title, &t.message, t.hint.as_deref());
                                    ui.add_space(6.0);
                                }
                                if let Some(e) = &self.form_general_error.clone() {
                                    widgets::error_box(ui, &pal, self.tr("Проверьте форму", "Check the form"), e, None);
                                    ui.add_space(6.0);
                                }

                                ui.horizontal(|ui| {
                                    let busy = self.sync_req.is_some();
                                    let label = if busy { self.tr("Авторизация и загрузка…", "Signing in and loading…") } else { self.tr("Подключиться и загрузить", "Connect and load") };
                                    if widgets::primary_button(ui, &pal, label, !busy).clicked() {
                                        if self.save_credentials_from_form(true) {
                                            self.toast(self.tr("Ключи сохранены, загружаем устройства…", "Credentials saved, loading devices…"), ToastKind::Info);
                                        }
                                    }
                                    if widgets::secondary_button(ui, &pal, self.tr("Демо-режим", "Demo mode"), !busy).clicked() {
                                        self.enter_demo(false);
                                    }
                                    if widgets::ghost_button(ui, &pal, self.tr("Как получить ключи?", "How to get the keys?")).clicked() {
                                        self.show_help = !self.show_help;
                                    }
                                });
                            });

                            if self.show_help {
                                ui.add_space(10.0);
                                widgets::soft_card(&pal).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(self.tr("Где взять API Access ID и Secret", "Where to get the API Access ID and Secret")).color(pal.text).font(theme::font_semibold(14.0)));
                                    ui.add_space(4.0);
                                    let steps = if self.lang == Lang::Ru {
                                        vec![
                                            "1. Зайдите на iot.tuya.com под своей учётной записью Tuya (тем же аккаунтом, к которому привязано приложение Smart Life / Tuya).",
                                            "2. Cloud → Development → Create Cloud Project. Выберите Data Center, совпадающий с регионом вашего аккаунта (например, Central Europe для EU).",
                                            "3. В проекте включите сервисы: IoT Core, Authorization, Device Status Notification (и Smart Home Basic Service, если доступен).",
                                            "4. Devices → Link App Account: отсканируйте QR-код в приложении Tuya и разрешите доступ либо добавьте Device ID вручную на вкладке Devices.",
                                            "5. Откройте проект → Overview: скопируйте Access ID / Client ID и Access Secret / Client Secret в форму слева.",
                                            "Важно: регион в приложении должен совпадать с Data Center проекта, иначе Tuya вернёт ошибку подписи или прав.",
                                        ]
                                    } else {
                                        vec![
                                            "1. Sign in at iot.tuya.com with the Tuya account that your Smart Life / Tuya app uses.",
                                            "2. Cloud → Development → Create Cloud Project. Choose the data center that matches your account region (e.g. Central Europe for EU).",
                                            "3. Enable the services on the project: IoT Core, Authorization, Device Status Notification (and Smart Home Basic Service if available).",
                                            "4. Devices → Link App Account: scan the QR code in the Tuya app and grant access, or add a device ID manually on the Devices tab.",
                                            "5. Open the project → Overview: copy Access ID / Client ID and Access Secret / Client Secret into the form.",
                                            "Important: the region selected in the app must match the project data center, otherwise Tuya returns a signature or permission error.",
                                        ]
                                    };
                                    for s in steps {
                                        ui.add(egui::Label::new(RichText::new(s).color(pal.muted).font(theme::font_regular(12.5))).wrap());
                                        ui.add_space(2.0);
                                    }
                                });
                            }

                            ui.add_space(10.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · TinyTuya UI {} · tinytuya {}",
                                        self.tr("Ключи хранятся только на этом компьютере", "Credentials stay on this computer"),
                                        update::APP_CURRENT_VERSION,
                                        self.tinytuya_version()
                                    ))
                                    .color(pal.faint)
                                    .font(theme::font_regular(11.5)),
                                );
                            });
                        });
                    });
                    ui.add_space(20.0);
                });
            });
    }
}

pub const REGIONS: [(&str, RegionLabel); 7] = [
    ("eu", RegionLabel::new("Европа (Центральная)", "Europe (Central)")),
    ("eu-w", RegionLabel::new("Европа (Западная)", "Europe (Western)")),
    ("us", RegionLabel::new("Америка (Западная)", "America (Western)")),
    ("us-e", RegionLabel::new("Америка (Восточная)", "America (Eastern)")),
    ("in", RegionLabel::new("Индия", "India")),
    ("sg", RegionLabel::new("Сингапур", "Singapore")),
    ("cn", RegionLabel::new("Китай", "China")),
];

pub struct RegionLabel {
    ru: &'static str,
    en: &'static str,
}

impl RegionLabel {
    const fn new(ru: &'static str, en: &'static str) -> Self {
        Self { ru, en }
    }
    pub fn text(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Ru => self.ru,
            Lang::En => self.en,
        }
    }
}

pub fn region_label(code: &str, lang: Lang) -> String {
    for r in REGIONS {
        if r.0 == code {
            return format!("{} ({})", r.1.text(lang), r.0);
        }
    }
    code.to_string()
}

pub fn region_name_only(code: &str, lang: Lang) -> String {
    for r in REGIONS {
        if r.0 == code {
            return r.1.text(lang).to_string();
        }
    }
    code.to_string()
}
