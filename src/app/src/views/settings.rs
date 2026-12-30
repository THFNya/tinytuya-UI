//! Settings window: interface, cloud credentials, updates, diagnostics.

use crate::config;
use crate::exports;
use crate::i18n::{describe_bridge_error, Lang};
use crate::platform;
use crate::state::*;
use crate::theme;
use crate::update::{self, APP_CURRENT_VERSION};
use crate::widgets::{self, ToastKind};
use crate::views::onboarding::{region_label, REGIONS};
use eframe::egui::{self, Align, CornerRadius, Frame, Label, Layout, Margin, RichText, Stroke};

impl App {
    pub fn open_settings(&mut self, ctx: &egui::Context) {
        let _ = ctx;
        if let Some(c) = &self.settings.credentials {
            self.form_region = c.region.clone();
            self.form_key = c.api_key.clone();
            self.form_device_id = c.api_device_id.clone();
        }
        self.form_secret = self.api_secret.clone();
        self.form_error = None;
        self.form_general_error = None;
        self.form_notice = None;
        self.settings_creds_dirty_msg = None;
        self.confirm_clear_creds = false;
        self.confirm_remove_overlay = false;
        self.overlay_meta = update::overlay_meta(&self.paths);
        self.settings_open = true;
    }

    pub fn view_settings(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let lang = self.lang;
        let max_h = (ctx.available_rect().height() - 70.0).max(360.0);
        let mut open = self.settings_open;
        let mut close_requested = false;

        egui::Window::new(self.tr("Настройки", "Settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(720.0)
            .default_height(max_h.min(780.0))
            .max_height(max_h)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                Frame::new()
                    .fill(pal.panel)
                    .stroke(Stroke::new(1.0_f32, pal.border_strong))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    // ---------------- Interface ----------------
                    widgets::soft_card(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, &pal, self.tr("Интерфейс", "Interface"));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(self.tr("Язык", "Language")).color(pal.muted).font(theme::font_medium(12.5)));
                            for l in [Lang::Ru, Lang::En] {
                                let label = if l == Lang::Ru { "Русский" } else { "English" };
                                if widgets::tab_button(ui, &pal, label, self.lang == l).clicked() {
                                    self.set_language(ui.ctx(), l);
                                }
                            }
                            ui.add_space(12.0);
                            ui.label(RichText::new(self.tr("Тема", "Theme")).color(pal.muted).font(theme::font_medium(12.5)));
                            if widgets::tab_button(ui, &pal, self.tr("Тёмная", "Dark"), self.settings.theme == "dark").clicked() && self.settings.theme != "dark" {
                                self.toggle_theme(ui.ctx());
                            }
                            if widgets::tab_button(ui, &pal, self.tr("Светлая", "Light"), self.settings.theme == "light").clicked() && self.settings.theme != "light" {
                                self.toggle_theme(ui.ctx());
                            }
                        });
                        ui.add_space(2.0);
                        widgets::muted(
                            ui,
                            &pal,
                            self.tr(
                                "Язык по умолчанию — русский, тема по умолчанию — тёмная. Выбор сохраняется между запусками.",
                                "Russian is the default language and dark is the default theme. The choice is persisted between launches.",
                            ),
                        );
                    });
                    ui.add_space(10.0);

                    // ---------------- Cloud credentials ----------------
                    widgets::soft_card(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, &pal, self.tr("Облако Tuya", "Tuya Cloud"));
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(self.tr(
                                    "Ключи хранятся в settings.json; API Secret шифруется средствами Windows DPAPI для текущего пользователя. При изменении ключей или региона кэш устройств очищается.",
                                    "Credentials are stored in settings.json; the API secret is encrypted with Windows DPAPI for the current user. Changing the keys or region clears the cached devices.",
                                ))
                                .color(pal.muted)
                                .font(theme::font_regular(12.0)),
                            )
                            .wrap(),
                        );
                        ui.add_space(6.0);
                        let full = ui.available_width();
                        let show_label = self.tr("Показать", "Show");
                        let device_hint = self.tr("можно оставить пустым", "can be left empty");
                        let region_text = region_label(&self.form_region, lang);
                        egui::Grid::new("settings_cloud_grid").num_columns(2).spacing([10.0, 7.0]).show(ui, |ui| {
                            ui.label(RichText::new(self.tr("Регион", "Region")).color(pal.muted).font(theme::font_medium(12.5)));
                            egui::ComboBox::from_id_salt("settings_region").selected_text(region_text).width(280.0).show_ui(ui, |ui| {
                                for r in REGIONS {
                                    ui.selectable_value(&mut self.form_region, r.0.to_string(), r.1.text(lang));
                                }
                            });
                            ui.end_row();
                            ui.label(RichText::new("API Access ID").color(pal.muted).font(theme::font_medium(12.5)));
                            widgets::text_input(ui, &mut self.form_key, "xxxxxxxxxxxxxxxxxxxx", false, 360.0);
                            ui.end_row();
                            ui.label(RichText::new("API Access Secret").color(pal.muted).font(theme::font_medium(12.5)));
                            ui.horizontal(|ui| {
                                widgets::text_input(ui, &mut self.form_secret, "••••••••••••••••••••", !self.form_show_secret, 300.0);
                                ui.checkbox(&mut self.form_show_secret, RichText::new(show_label).font(theme::font_regular(12.0)));
                            });
                            ui.end_row();
                            ui.label(RichText::new(self.tr("Device ID (необязательно)", "Device ID (optional)")).color(pal.muted).font(theme::font_medium(12.5)));
                            widgets::text_input(ui, &mut self.form_device_id, device_hint, false, 360.0);
                            ui.end_row();
                        });
                        let _ = full;
                        ui.add_space(6.0);
                        if let Some(err) = &self.form_error.clone() {
                            let t = describe_bridge_error(lang, err);
                            widgets::error_box(ui, &pal, &t.title, &t.message, t.hint.as_deref());
                        }
                        if let Some(e) = &self.form_general_error.clone() {
                            widgets::error_box(ui, &pal, self.tr("Проверьте форму", "Check the form"), e, None);
                        }
                        if let Some(msg) = &self.settings_creds_dirty_msg.clone() {
                            widgets::info_box(ui, &pal, msg);
                        }
                        if let Some(st) = &self.sync_req {
                            widgets::busy_line(ui, &pal, &format!("{} {} / {}", self.tr("Синхронизация…", "Syncing…"), st.index, st.total));
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            let busy = self.sync_req.is_some();
                            if widgets::primary_button(ui, &pal, self.tr("Сохранить и синхронизировать", "Save and sync"), !busy).clicked() {
                                if self.save_credentials_from_form(true) {
                                    self.settings_creds_dirty_msg = Some(self.tr("Ключи сохранены, запущена синхронизация…", "Credentials saved, sync started…").into());
                                }
                            }
                            if widgets::secondary_button(ui, &pal, self.tr("Только сохранить", "Save only"), !busy).clicked() {
                                if self.save_credentials_from_form(false) {
                                    self.settings_creds_dirty_msg = Some(self.tr("Ключи сохранены.", "Credentials saved.").into());
                                    self.toast(self.tr("Ключи сохранены", "Credentials saved"), ToastKind::Success);
                                }
                            }
                            if self.settings.credentials.is_some() {
                                if widgets::danger_button(ui, &pal, self.tr("Удалить учётные данные", "Remove credentials"), !busy).clicked() {
                                    self.confirm_clear_creds = true;
                                }
                            }
                        });
                        if self.confirm_clear_creds {
                            ui.add_space(6.0);
                            Frame::new()
                                .fill(pal.danger_soft)
                                .stroke(Stroke::new(1.0_f32, pal.danger.gamma_multiply(0.4)))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(self.tr(
                                                "Удалить сохранённые ключи и кэш устройств? Придётся заново ввести данные облака. Локальные настройки подключения сохранятся.",
                                                "Remove the saved credentials and cached devices? You will need to enter the cloud credentials again. Per-device connection settings are kept.",
                                            ))
                                            .color(pal.text)
                                            .font(theme::font_regular(12.5)),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if widgets::danger_button(ui, &pal, self.tr("Да, удалить", "Yes, remove"), true).clicked() {
                                            self.confirm_clear_creds = false;
                                            close_requested = true;
                                            self.delete_credentials();
                                        }
                                        if widgets::secondary_button(ui, &pal, self.tr("Отмена", "Cancel"), true).clicked() {
                                            self.confirm_clear_creds = false;
                                        }
                                    });
                                });
                        }
                    });
                    ui.add_space(10.0);

                    // ---------------- tinytuya updates ----------------
                    widgets::soft_card(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            widgets::section_title(ui, &pal, self.tr("Библиотека tinytuya", "tinytuya library"));
                            widgets::badge(ui, &format!("v{}", self.tinytuya_version()), pal.accent, pal.accent_soft);
                            if self.overlay_active() {
                                widgets::badge(ui, self.tr("обновление из GitHub", "GitHub overlay"), pal.success, pal.success_soft);
                            } else {
                                widgets::badge(ui, self.tr("встроенная версия", "bundled version"), pal.muted, pal.card_alt);
                            }
                        });
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(self.tr(
                                    "Приложение проверяет релизы jasonacox/tinytuya на GitHub и при необходимости скачивает новый исходный пакет в пользовательскую папку pylib поверх встроенной версии. Зависимости (requests, cryptography) поставляются с приложением; если новая версия tinytuya потребует новых зависимостей, обновление автоматически откатится.",
                                    "The app checks jasonacox/tinytuya releases on GitHub and downloads the new source package into a per-user pylib overlay on top of the bundled version. Dependencies (requests, cryptography) ship with the app; if a new tinytuya requires new dependencies, the update is rolled back automatically.",
                                ))
                                .color(pal.muted)
                                .font(theme::font_regular(12.0)),
                            )
                            .wrap(),
                        );
                        if let Some(meta) = &self.overlay_meta {
                            widgets::muted(ui, &pal, &format!("{}: {} · {} · {}", self.tr("Установлено", "Installed"), meta.installed_at, meta.tag, meta.source_url));
                        }
                        ui.add_space(4.0);
                        let mut c1 = self.settings.auto_check_tinytuya;
                        let mut c2 = self.settings.auto_install_tinytuya;
                        ui.checkbox(&mut c1, RichText::new(self.tr("Проверять обновления автоматически (при запуске и раз в 12 часов)", "Check for updates automatically (at startup and every 12 hours)")).font(theme::font_regular(12.5)));
                        ui.checkbox(&mut c2, RichText::new(self.tr("Устанавливать найденные обновления автоматически", "Install available updates automatically")).font(theme::font_regular(12.5)));
                        if c1 != self.settings.auto_check_tinytuya || c2 != self.settings.auto_install_tinytuya {
                            self.settings.auto_check_tinytuya = c1;
                            self.settings.auto_install_tinytuya = c2;
                            self.save_settings_now();
                        }
                        if let Some(ts) = self.settings.last_tinytuya_check.checked_mul(1) {
                            if ts > 0 {
                                let text = chrono::DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
                                widgets::muted(ui, &pal, &format!("{}: {}", self.tr("Последняя проверка", "Last check"), text));
                            }
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            let can_check = self.bridge_ready && !self.tinytuya_checking && !self.tinytuya_installing;
                            let check_label = if self.tinytuya_checking { self.tr("Проверка…", "Checking…") } else { self.tr("Проверить обновления", "Check for updates") };
                            if widgets::secondary_button(ui, &pal, check_label, can_check).clicked() {
                                self.start_update_check(false);
                            }
                            if self.tinytuya_checking {
                                ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                            }
                            if let Some(info) = self.tinytuya_update.clone() {
                                if info.newer {
                                    let label = if self.tinytuya_installing { self.tr("Установка…", "Installing…").to_string() } else { format!("{} v{}", self.tr("Установить", "Install"), info.latest) };
                                    if widgets::primary_button(ui, &pal, &label, !self.tinytuya_checking && !self.tinytuya_installing).clicked() {
                                        self.start_update_install();
                                    }
                                    if !info.release_url.is_empty() && widgets::ghost_button(ui, &pal, self.tr("Страница релиза", "Release page")).clicked() {
                                        platform::open_url(&info.release_url);
                                    }
                                } else {
                                    widgets::badge(ui, self.tr("Установлена последняя версия", "Up to date"), pal.success, pal.success_soft);
                                }
                            }
                            if self.tinytuya_installing {
                                ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                                widgets::muted(ui, &pal, self.tr("Загрузка с GitHub и проверка импорта…", "Downloading from GitHub and verifying the import…"));
                            }
                            let has_overlay = self.overlay_active() || self.paths.pylib_dir().join("tinytuya").exists();
                            if has_overlay && !self.tinytuya_installing {
                                if widgets::ghost_button(ui, &pal, self.tr("Вернуться к встроенной версии", "Revert to bundled version")).clicked() {
                                    self.confirm_remove_overlay = true;
                                }
                            }
                        });
                        if self.confirm_remove_overlay {
                            ui.add_space(6.0);
                            widgets::warning_box(ui, &pal, self.tr("Удалить обновление tinytuya из pylib и вернуться к версии, встроенной в приложение?", "Remove the tinytuya overlay from pylib and revert to the version bundled with the app?"));
                            ui.horizontal(|ui| {
                                if widgets::danger_button(ui, &pal, self.tr("Да, вернуть встроенную", "Yes, revert"), true).clicked() {
                                    self.remove_overlay_now();
                                }
                                if widgets::secondary_button(ui, &pal, self.tr("Отмена", "Cancel"), true).clicked() {
                                    self.confirm_remove_overlay = false;
                                }
                            });
                        }
                        if let Some(e) = &self.tinytuya_check_error.clone() {
                            ui.add_space(4.0);
                            widgets::error_box(ui, &pal, self.tr("Не удалось проверить обновления", "Failed to check for updates"), e, None);
                        }
                        if let Some(e) = &self.tinytuya_install_error.clone() {
                            ui.add_space(4.0);
                            widgets::error_box(ui, &pal, self.tr("Ошибка обновления tinytuya", "tinytuya update error"), e, None);
                        }
                        if let Some(info) = self.tinytuya_update.clone() {
                            if info.newer {
                                ui.add_space(4.0);
                                widgets::info_box(ui, &pal, &format!("{}: v{} → v{} ({})", self.tr("Доступно обновление", "Update available"), self.tinytuya_version(), info.latest, if info.published_at.is_empty() { self.tr("дата не указана", "date unknown") } else { &info.published_at }));
                            }
                            if !info.notes.trim().is_empty() {
                                ui.collapsing(self.tr("Что нового в релизе", "Release notes"), |ui| {
                                    ui.add(Label::new(RichText::new(&info.notes).color(pal.muted).font(theme::font_regular(12.0))).wrap());
                                });
                            }
                        }
                    });
                    ui.add_space(10.0);

                    // ---------------- App updates ----------------
                    widgets::soft_card(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            widgets::section_title(ui, &pal, self.tr("Обновления приложения", "Application updates"));
                            widgets::badge(ui, &format!("TinyTuya UI v{APP_CURRENT_VERSION}"), pal.accent, pal.accent_soft);
                            if update::app_update_configured() {
                                widgets::badge(ui, update::APP_UPDATE_REPO, pal.success, pal.success_soft);
                            } else {
                                widgets::badge(ui, self.tr("заглушка · репозиторий не указан", "stub · repository not set"), pal.warning, pal.warning_soft);
                            }
                        });
                        ui.add_space(2.0);
                        if !update::app_update_configured() {
                            ui.add(
                                Label::new(
                                    RichText::new(self.tr(
                                        "Механизм автоматической проверки и установки обновлений из вашего GitHub-репозитория уже готов, но адрес репозитория пока не задан. После публикации первого релиза укажите его в коде: src/app/src/update.rs → APP_UPDATE_REPO = \"владелец/репозиторий\" — и пересоберите приложение. Приложение будет искать в последнем релизе ZIP-ассет с именем TinyTuyaUI-…-win64.zip и (при наличии) SHA256SUMS.txt, скачает его, проверит контрольную сумму и заменит файлы при перезапуске.",
                                        "The pipeline for checking and installing updates from your GitHub repository is ready, but the repository address is not set yet. After publishing the first release, set src/app/src/update.rs → APP_UPDATE_REPO = \"owner/repo\" and rebuild. The app will look for a ZIP asset named TinyTuyaUI-…-win64.zip (and an optional SHA256SUMS.txt) in the latest release, download it, verify the checksum and replace the files on restart.",
                                    ))
                                    .color(pal.muted)
                                    .font(theme::font_regular(12.0)),
                                )
                                .wrap(),
                            );
                        }
                        ui.add_space(4.0);
                        let mut auto_app = self.settings.auto_check_app;
                        ui.add_enabled_ui(update::app_update_configured(), |ui| {
                            if ui.checkbox(&mut auto_app, RichText::new(self.tr("Проверять обновления приложения при запуске", "Check for app updates at startup")).font(theme::font_regular(12.5))).changed() {
                                self.settings.auto_check_app = auto_app;
                                self.save_settings_now();
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            let can_check = update::app_update_configured() && !self.app_checking && !self.app_installing;
                            let label = if self.app_checking { self.tr("Проверка…", "Checking…") } else { self.tr("Проверить обновления приложения", "Check for app updates") };
                            if widgets::secondary_button(ui, &pal, label, can_check).clicked() {
                                self.start_app_check(false);
                            }
                            if self.app_checking {
                                ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                            }
                            if self.app_installing {
                                ui.add(egui::Spinner::new().size(15.0).color(pal.accent));
                                widgets::muted(ui, &pal, self.tr("Загрузка и подготовка обновления…", "Downloading and staging the update…"));
                            }
                        });
                        if let Some(err) = &self.app_check_error.clone() {
                            ui.add_space(4.0);
                            widgets::error_box(ui, &pal, self.tr("Не удалось проверить обновления приложения", "Failed to check for app updates"), err, None);
                        }
                        if let Some(err) = &self.app_install_error.clone() {
                            ui.add_space(4.0);
                            widgets::error_box(ui, &pal, self.tr("Ошибка обновления приложения", "App update error"), err, None);
                        }
                        if let Some(info) = self.app_update.clone() {
                            if info.configured {
                                ui.add_space(4.0);
                                if info.newer {
                                    if info.asset_url.is_empty() {
                                        widgets::warning_box(ui, &pal, &format!("{} v{} {}", self.tr("Релиз", "Release"), info.latest, self.tr("найден, но в нём нет подходящего ZIP-ассета TinyTuyaUI-…-win64.zip.", "was found, but it has no matching TinyTuyaUI-…-win64.zip asset.")));
                                    } else {
                                        widgets::info_box(ui, &pal, &format!("{}: v{} → v{} · {}", self.tr("Доступно обновление", "Update available"), APP_CURRENT_VERSION, info.latest, info.asset_name));
                                        ui.horizontal_wrapped(|ui| {
                                            let label = if self.app_installing { self.tr("Установка…", "Installing…").to_string() } else { format!("{} v{}", self.tr("Скачать и установить", "Download and install"), info.latest) };
                                            if widgets::primary_button(ui, &pal, &label, !self.app_checking && !self.app_installing && !self.app_exit_pending).clicked() {
                                                self.start_app_install();
                                            }
                                            if widgets::ghost_button(ui, &pal, self.tr("Страница релиза", "Release page")).clicked() {
                                                platform::open_url(&info.release_url);
                                            }
                                        });
                                        widgets::muted(ui, &pal, self.tr("После установки приложение закроется, заменит свои файлы и запустится заново. Журнал установщика: %LOCALAPPDATA%\\TinyTuyaUI\\updates\\updater.log", "After staging, the app closes, replaces its files and restarts. Updater log: %LOCALAPPDATA%\\TinyTuyaUI\\updates\\updater.log"));
                                    }
                                } else {
                                    widgets::badge(ui, self.tr("Установлена последняя версия", "Up to date"), pal.success, pal.success_soft);
                                }
                                if !info.notes.trim().is_empty() {
                                    ui.collapsing(self.tr("Что нового", "Release notes"), |ui| {
                                        ui.add(Label::new(RichText::new(&info.notes).color(pal.muted).font(theme::font_regular(12.0))).wrap());
                                    });
                                }
                            }
                        }
                    });
                    ui.add_space(10.0);

                    // ---------------- Diagnostics ----------------
                    widgets::soft_card(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, &pal, self.tr("Данные и диагностика", "Data and diagnostics"));
                        ui.add_space(4.0);
                        let info = self.bridge_info.clone();
                        let rows: Vec<(String, String)> = vec![
                            (self.tr("Папка данных", "Data folder").into(), self.paths.data_dir.display().to_string()),
                            (self.tr("Настройки", "Settings").into(), self.paths.settings_file().display().to_string()),
                            (self.tr("Кэш устройств", "Device cache").into(), self.paths.cache_file().display().to_string()),
                            (self.tr("Окружение Python", "Python runtime").into(), self.runtime.as_ref().map(|r| r.runtime_dir.display().to_string()).unwrap_or_else(|| "—".into())),
                            (self.tr("Обновления tinytuya (pylib)", "tinytuya overlay (pylib)").into(), self.paths.pylib_dir().display().to_string()),
                            (self.tr("Журналы", "Logs").into(), self.paths.logs_dir().display().to_string()),
                            (self.tr("Версии", "Versions").into(), format!(
                                "TinyTuya UI {APP_CURRENT_VERSION} · bridge {} · Python {} · tinytuya {}{}",
                                info.as_ref().map(|i| i.bridge_version.as_str()).unwrap_or("—"),
                                info.as_ref().map(|i| i.python_version.as_str()).unwrap_or("—"),
                                self.tinytuya_version(),
                                if self.overlay_active() { " (overlay)" } else { "" }
                            )),
                        ];
                        for (k, v) in &rows {
                            ui.horizontal_wrapped(|ui| {
                                widgets::cell_label(ui, 190.0, 20.0, RichText::new(k).color(pal.muted).font(theme::font_regular(12.5)));
                                ui.add(Label::new(RichText::new(v).color(pal.text).font(theme::font_mono(11.5))).wrap());
                            });
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if widgets::secondary_button(ui, &pal, self.tr("Открыть папку данных", "Open data folder"), true).clicked() {
                                config::open_folder(&self.paths.data_dir);
                            }
                            if widgets::secondary_button(ui, &pal, self.tr("Открыть папку логов", "Open logs folder"), true).clicked() {
                                config::open_folder(&self.paths.logs_dir());
                            }
                            if widgets::secondary_button(ui, &pal, self.tr("Копировать диагностику", "Copy diagnostics"), true).clicked() {
                                let mut text = String::new();
                                text.push_str(&format!("TinyTuya UI {APP_CURRENT_VERSION}\n"));
                                if let Some(i) = &info {
                                    text.push_str(&format!("bridge={} python={} tinytuya={} overlay={}\n", i.bridge_version, i.python_version, i.tinytuya_version, i.tinytuya_overlay));
                                    text.push_str(&format!("tinytuya_file={}\n", i.tinytuya_file));
                                }
                                for (k, v) in &rows {
                                    text.push_str(&format!("{k}: {v}\n"));
                                }
                                let text = text.clone();
                                self.copy_text(ui.ctx(), &text);
                            }
                        });
                        ui.add_space(2.0);
                        widgets::muted(ui, &pal, self.tr("По умолчанию данные лежат в %LOCALAPPDATA%\\TinyTuyaUI. Переменная окружения TINYTUYA_UI_DATA_DIR или аргумент --data-dir позволяют указать другую папку. Диагностика не содержит ключей.", "By default data lives in %LOCALAPPDATA%\\TinyTuyaUI. The TINYTUYA_UI_DATA_DIR environment variable or --data-dir argument selects another folder. Diagnostics never include secrets."));
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::secondary_button(ui, &pal, self.tr("Закрыть", "Close"), true).clicked() {
                            close_requested = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            widgets::muted(ui, &pal, &format!("TinyTuya UI {} · MIT", exports::now_local().split(' ').next().unwrap_or("")));
                        });
                    });
                });
            });

        if close_requested {
            open = false;
        }
        self.settings_open = open;
        if !open {
            self.flush_cache_now();
        }
    }

    pub fn delete_credentials(&mut self) {
        if self.demo_mode {
            self.exit_demo();
        }
        self.settings.credentials = None;
        self.api_secret.clear();
        self.form_key.clear();
        self.form_secret.clear();
        self.form_device_id.clear();
        self.form_error = None;
        self.form_general_error = None;
        self.form_notice = None;
        self.cache.devices.clear();
        self.cache.fetched_at.clear();
        self.cache.raw_getdevices = None;
        self.cache.local_snapshots.clear();
        self.cache.discovered.clear();
        self.selected_device = None;
        self.selected_dp = None;
        self.sync_req = None;
        self.sync_error = None;
        self.refresh_errors.clear();
        self.sessions.clear();
        self.local_last.clear();
        self.cloud_logs.clear();
        self.cloud_cmd_view = CloudCmdView::default();
        self.settings.selected_device.clear();
        self.raw_key.clear();
        self.save_settings_now();
        self.mark_cache_dirty();
        self.flush_cache_now();
        self.toast(self.tr("Учётные данные удалены", "Credentials removed"), ToastKind::Info);
    }
}
