//! "Exchange" tab: per-session logs of the local protocol exchange.

use crate::exports;
use crate::i18n::{action_label, local_error_short, note_text};
use crate::models::*;
use crate::state::*;
use crate::theme;
use crate::views::commands::code_block;
use crate::widgets::{self, ToastKind};
use eframe::egui::{self, Align, CornerRadius, Frame, Label, Layout, Margin, RichText, Stroke};

/// Compact "what was sent / what was received" frame list shown inline under a
/// local error (Overview) or under the device response (Control tab).  The full
/// version with more details lives in the Exchange tab.
pub fn compact_exchange(
    ui: &mut egui::Ui,
    pal: &theme::Palette,
    lang: crate::i18n::Lang,
    result: &LocalResult,
    salt: &str,
    default_open: bool,
) {
    let frames = &result.exchange.frames;
    let notes = &result.exchange.notes;
    if frames.is_empty() && notes.is_empty() {
        return;
    }
    let pick = |ru: &'static str, en: &'static str| crate::i18n::pick(lang, ru, en);
    let header = format!(
        "{}: {} {}",
        pick("Обмен с устройством — что отправлено и что получено", "Exchange — what was sent and received"),
        frames.len(),
        pick("кадр(ов)", "frame(s)")
    );
    egui::CollapsingHeader::new(RichText::new(header).color(pal.text).font(theme::font_medium(12.5)))
        .id_salt(("compact_exchange", salt, frames.len(), result.duration_ms))
        .default_open(default_open)
        .show(ui, |ui| {
            if let Some(v) = result.effective.version {
                widgets::muted(
                    ui,
                    &pal,
                    &format!(
                        "{}: v{v:.1} ({}) · {} {} · {} {} {}",
                        pick("Протокол", "Protocol"),
                        result.effective.dev_type,
                        pick("попыток", "attempts"),
                        result.tried_versions.len().max(1),
                        pick("длительность", "duration"),
                        result.duration_ms,
                        pick("мс", "ms"),
                    ),
                );
            }
            if result.tried_versions.len() > 1 {
                widgets::muted(
                    ui,
                    &pal,
                    &format!("{}: {}", pick("Проверенные версии", "Versions tried"), result.tried_versions.join(", ")),
                );
            }
            for f in frames {
                ui.horizontal_wrapped(|ui| {
                    let (dir, fg, bg) = if f.dir == "tx" {
                        (pick("ОТПРАВКА", "SEND"), pal.accent, pal.accent_soft)
                    } else {
                        (pick("ОТВЕТ", "RECV"), pal.success, pal.success_soft)
                    };
                    widgets::badge(ui, dir, fg, bg);
                    ui.label(
                        RichText::new(format!(
                            "{} ({})",
                            f.cmd_name,
                            f.cmd.map(|c| c.to_string()).unwrap_or_else(|| "?".into())
                        ))
                        .color(pal.text)
                        .font(theme::font_semibold(12.5)),
                    );
                    let mut meta = format!(
                        "seq={} · len={} B",
                        f.seqno.map(|s| s.to_string()).unwrap_or_else(|| "?".into()),
                        f.length_bytes
                    );
                    if let Some(rc) = f.retcode {
                        meta.push_str(&format!(" · retcode={rc}"));
                    }
                    widgets::muted(ui, &pal, &meta);
                    widgets::copy_button(ui, &pal, &f.frame_hex, pick("Копировать кадр (hex)", "Copy frame (hex)"));
                });
                Frame::new()
                    .fill(pal.code_bg)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(&f.frame_hex).color(pal.muted).font(theme::font_mono(10.5)))
                                .wrap(),
                        );
                    });
                ui.add_space(3.0);
            }
            for n in notes {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("· [{}] {}", n.t, note_text(lang, &n.kind)))
                            .color(pal.muted)
                            .font(theme::font_regular(11.5)),
                    )
                    .wrap(),
                );
            }
        });
}

impl App {
    pub fn view_tab_exchange(&mut self, ui: &mut egui::Ui, device: &DeviceRecord) {
        let pal = self.pal;
        let lang = self.lang;
        let sessions = self.sessions.get(&device.id).cloned().unwrap_or_default();

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{}: {}", self.tr("Сессий в журнале", "Logged sessions"), sessions.len())).color(pal.muted).font(theme::font_regular(13.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::danger_button(ui, &pal, self.tr("Очистить журнал", "Clear log"), !sessions.is_empty()).clicked() {
                    self.sessions.remove(&device.id);
                    self.toast(self.tr("Журнал обмена очищен", "Exchange log cleared"), ToastKind::Info);
                }
                if widgets::secondary_button(ui, &pal, self.tr("Сохранить всё (TXT)", "Save all (TXT)"), !sessions.is_empty()).clicked() {
                    let mut text = String::new();
                    for s in &sessions {
                        text.push_str(&exports::exchange_text(lang, s));
                        text.push_str("\n\n");
                    }
                    let name = format!("exchange-{}.txt", crate::views::safe_file_stem(&device.name, &device.id));
                    self.save_with_dialog(&name, self.tr("Текстовый файл", "Text file"), "txt", &text);
                }
                if widgets::secondary_button(ui, &pal, self.tr("Копировать последний (TXT)", "Copy latest (TXT)"), !sessions.is_empty()).clicked() {
                    if let Some(s) = sessions.first() {
                        let text = exports::exchange_text(lang, s);
                        self.copy_text(ui.ctx(), &text);
                    }
                }
            });
        });
        ui.add_space(4.0);

        // ---- Live listener: captures pushed/changed DPs, including undocumented ones ----
        let monitor_here = self.monitor_req.as_ref().filter(|m| m.device_id == device.id).cloned();
        let monitor_other = self.monitor_req.as_ref().map(|m| m.device_id != device.id).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            if monitor_here.is_some() {
                let stopping = self.monitor_req.as_ref().map(|m| m.stopping).unwrap_or(false);
                if widgets::danger_button(
                    ui,
                    &pal,
                    if stopping { self.tr("Остановка…", "Stopping…") } else { self.tr("Остановить прослушивание", "Stop listening") },
                    !stopping,
                )
                .clicked()
                {
                    self.stop_monitor();
                }
            } else {
                let start_label = match lang {
                    crate::i18n::Lang::Ru => format!("Слушать устройство ({} с)", self.monitor_seconds),
                    crate::i18n::Lang::En => format!("Listen to the device ({} s)", self.monitor_seconds),
                };
                if widgets::primary_button(ui, &pal, &start_label, self.monitor_req.is_none() && self.local_req.is_none() && !self.demo_mode).clicked() {
                    self.start_monitor(&device.id);
                }
                egui::ComboBox::from_id_salt("monitor_duration")
                    .selected_text(format!("{} с", self.monitor_seconds))
                    .width(78.0)
                    .show_ui(ui, |ui| {
                        for secs in [15u32, 30, 60, 120] {
                            let label = match lang {
                                crate::i18n::Lang::Ru => format!("{secs} с"),
                                crate::i18n::Lang::En => format!("{secs} s"),
                            };
                            ui.selectable_value(&mut self.monitor_seconds, secs, label);
                        }
                    });
            }
            let local_busy = self.local_req.is_some();
            let detect_label = self.tr("Определить доступные DP", "Detect available DPs");
            if widgets::secondary_button(ui, &pal, detect_label, !local_busy && self.monitor_req.is_none()).clicked() {
                self.start_local(&device.id, "detect_dps", serde_json::json!({}));
            }
            if widgets::secondary_button(ui, &pal, self.tr("Опросить локально", "Poll locally"), !local_busy && self.monitor_req.is_none()).clicked() {
                self.start_local_status(&device.id);
            }
        });
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(self.tr(
                    "Прослушивание удерживает локальное соединение открытым и опрашивает устройство каждые несколько секунд: нажимайте кнопки на корпусе или меняйте состояние — новые и изменившиеся DP появятся здесь, а DP вне облачной схемы будут помечены как «Неописанный DP».",
                    "Listening keeps a persistent local connection open and polls the device every few seconds: press buttons on the device or change its state — new and changed DPs appear here, and DPs outside the cloud schema are marked as “Undocumented DP”.",
                ))
                .color(pal.muted)
                .font(theme::font_regular(12.0)),
            )
            .wrap(),
        );
        if monitor_other {
            widgets::muted(ui, &pal, self.tr("Прослушивание сейчас идёт для другого устройства — остановите его в его вкладке «Обмен».", "Listening is currently running for another device — stop it in that device's “Exchange” tab."));
        }
        ui.add_space(6.0);

        if let Some(m) = &monitor_here {
            let m = m.clone();
            Frame::new()
                .fill(pal.card)
                .stroke(Stroke::new(1.0_f32, pal.accent.gamma_multiply(0.55)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if !m.stopping {
                            ui.add(egui::Spinner::new().size(16.0).color(pal.accent));
                        }
                        ui.label(
                            RichText::new(if m.stopping { self.tr("Остановка прослушивания…", "Stopping listening…") } else { self.tr("Прослушивание локального трафика", "Listening to local traffic") })
                                .color(pal.text)
                                .font(theme::font_semibold(14.5)),
                        );
                        let elapsed = m.started.elapsed().as_secs_f32();
                        let remaining = (m.duration as f32 - elapsed).max(0.0).ceil() as u32;
                        widgets::badge(ui, &format!("⏱ {remaining} {}", self.tr("с", "s")), pal.muted, pal.card_alt);
                        if m.connected {
                            widgets::badge(ui, self.tr("Соединение открыто", "Connection open"), pal.success, pal.success_soft);
                        } else {
                            widgets::badge(ui, self.tr("Подключение…", "Connecting…"), pal.warning, pal.warning_soft);
                        }
                        if m.version_switched {
                            widgets::badge(ui, self.tr("Протокол определён автоматически", "Protocol detected automatically"), pal.accent, pal.accent_soft);
                        }
                    });
                    let hidden_now: Vec<&MonitorChange> = m.changes.iter().filter(|c| exports::is_hidden_dp(device, &c.dp)).collect();
                    let mut hidden_ids: Vec<String> = hidden_now.iter().map(|c| c.dp.clone()).collect();
                    hidden_ids.sort_by_key(|k| k.parse::<i64>().unwrap_or(i64::MAX));
                    hidden_ids.dedup();
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        widgets::badge(ui, &format!("{}: {}", self.tr("Обновлений", "Updates"), m.updates), pal.accent, pal.accent_soft);
                        widgets::badge(ui, &format!("{}: {}", self.tr("Изменений DP", "DP changes"), m.changes.len()), pal.muted, pal.card_alt);
                        if !hidden_ids.is_empty() {
                            widgets::badge(ui, &format!("{}: {}", self.tr("Скрытые DP", "Undocumented DPs"), hidden_ids.join(", ")), pal.warning, pal.warning_soft);
                        }
                    });
                    if m.changes.is_empty() {
                        ui.add_space(6.0);
                        widgets::muted(ui, &pal, self.tr("Пока изменений нет. Нажмите физическую кнопку на устройстве или подождите его периодического отчёта.", "No changes yet. Press a physical button on the device or wait for its periodic report."));
                    } else {
                        ui.add_space(6.0);
                        let hidden_json = {
                            let mut map = serde_json::Map::new();
                            for c in m.changes.iter().rev() {
                                map.insert(c.dp.clone(), c.new.clone().unwrap_or(serde_json::Value::Null));
                            }
                            serde_json::Value::Object(map)
                        };
                        ui.horizontal_wrapped(|ui| {
                            widgets::copy_button(ui, &pal, &exports::pretty_json(&hidden_json), self.tr("Копировать изменения (JSON)", "Copy changes (JSON)"));
                            widgets::muted(ui, &pal, self.tr("Новые записи сверху. «Скрытый» = DP отсутствует в облачной схеме.", "Newest first. “Undocumented” = the DP is missing from the cloud schema."));
                        });
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .id_salt(("monitor_live_changes", device.id.as_str()))
                            .max_height(260.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for c in m.changes.iter().rev() {
                                    let hidden = exports::is_hidden_dp(device, &c.dp);
                                    let old_s = c.old.as_ref().map(|v| serde_json::to_string(v).unwrap_or_default());
                                    let new_s = c.new.as_ref().map(|v| serde_json::to_string(v).unwrap_or_default()).unwrap_or_else(|| "—".into());
                                    Frame::new()
                                        .fill(if hidden { pal.warning_soft } else { pal.card_alt })
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal_wrapped(|ui| {
                                                let time = c.at.split('T').nth(1).unwrap_or(&c.at).chars().take(8).collect::<String>();
                                                widgets::muted(ui, &pal, &format!("{time} · DP {}", c.dp));
                                                match &old_s {
                                                    Some(old) => {
                                                        widgets::badge(ui, old, pal.muted, pal.card_alt);
                                                        ui.label(RichText::new("→").color(pal.muted));
                                                        widgets::badge(ui, &new_s, pal.text, if hidden { pal.warning_soft } else { pal.card_alt });
                                                    }
                                                    None => {
                                                        widgets::badge(ui, &new_s, pal.text, if hidden { pal.warning_soft } else { pal.card_alt });
                                                    }
                                                }
                                                if hidden {
                                                    widgets::badge(ui, self.tr("Неописанный DP", "Undocumented DP"), pal.warning, pal.warning_soft);
                                                }
                                            });
                                        });
                                    ui.add_space(3.0);
                                }
                            });
                    }
                });
            ui.add_space(8.0);
        }

        if sessions.is_empty() {
            widgets::soft_card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(self.tr("Журнал обмена пока пуст", "The exchange log is empty")).color(pal.text).font(theme::font_semibold(14.0)));
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(self.tr(
                            "Выполните локальный опрос или отправьте команду во вкладке «Управление» — здесь появится покадровый лог: направление, команда протокола, seqno, длина, hex кадра и расшифрованный ответ. Ключи шифрования в журнал не попадают.",
                            "Run a local poll or send a command from the Control tab — a frame-by-frame log will appear here: direction, protocol command, seqno, length, frame hex and the decoded response. Encryption keys are never written to the log.",
                        ))
                        .color(pal.muted)
                        .font(theme::font_regular(12.5)),
                    )
                    .wrap(),
                );
            });
            return;
        }

        for (idx, session) in sessions.iter().enumerate() {
            let ok = session.ok;
            let err_short = local_error_short(lang, &session.result.error);
            let session_dps = exports::result_dps(&session.result);
            let hidden = exports::hidden_dps(device, &session_dps);
            Frame::new()
                .fill(pal.card)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if ok {
                            widgets::badge(ui, self.tr("Успешно", "Success"), pal.success, pal.success_soft);
                        } else {
                            widgets::badge(ui, self.tr("Ошибка", "Error"), pal.danger, pal.danger_soft);
                        }
                        ui.label(RichText::new(action_label(lang, &session.action)).color(pal.text).font(theme::font_semibold(14.5)));
                        widgets::muted(ui, &pal, &format!("· {} · {} · {} {}", session.at, session.target, session.duration_ms, self.tr("мс", "ms")));
                        if let Some(v) = session.effective_version {
                            widgets::muted(ui, &pal, &format!("· v{v:.1}"));
                        }
                        if session.result.effective.via_gateway.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                            widgets::badge(ui, self.tr("через шлюз", "via gateway"), pal.accent, pal.accent_soft);
                        }
                        if !hidden.is_empty() {
                            widgets::badge(
                                ui,
                                &format!("{}: {}", self.tr("Неописанные DP", "Undocumented DPs"), hidden.len()),
                                pal.warning,
                                pal.warning_soft,
                            );
                        }
                    });
                    if !err_short.is_empty() {
                        ui.add_space(2.0);
                        ui.add(Label::new(RichText::new(&err_short).color(pal.danger).font(theme::font_regular(12.0))).wrap());
                    }
                    ui.add_space(4.0);
                    let header = format!(
                        "{}: {} {} · {} {}",
                        self.tr("Кадры и ответ", "Frames and response"),
                        session.result.exchange.frames.len(),
                        self.tr("кадр(ов)", "frame(s)"),
                        session.result.exchange.notes.len(),
                        self.tr("заметок", "note(s)")
                    );
                    let first = idx == 0 && self.exchange_first_open;
                    egui::CollapsingHeader::new(RichText::new(header).color(pal.text).font(theme::font_medium(13.0)))
                        .id_salt(("exchange_session", device.id.as_str(), idx, session.at.as_str()))
                        .default_open(first)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let text = exports::exchange_text(lang, session);
                                let json = exports::exchange_json(session);
                                widgets::copy_button(ui, &pal, &text, self.tr("Копировать TXT", "Copy TXT"));
                                widgets::copy_button(ui, &pal, &json, self.tr("Копировать JSON", "Copy JSON"));
                                if let Some(v) = &session.result.response {
                                    let pretty = exports::pretty_json(v);
                                    widgets::copy_button(ui, &pal, &pretty, self.tr("Копировать ответ", "Copy response"));
                                }
                            });
                            ui.add_space(4.0);

                            // Undocumented DPs observed in this session (present in local dps, absent from cloud schema)
                            if !hidden.is_empty() {
                                Frame::new()
                                    .fill(pal.warning_soft)
                                    .stroke(Stroke::new(1.0_f32, pal.warning.gamma_multiply(0.35)))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let mut map = serde_json::Map::new();
                                        for (k, v) in &hidden {
                                            map.insert(k.clone(), v.clone());
                                        }
                                        let json = exports::pretty_json(&serde_json::Value::Object(map));
                                        ui.horizontal_wrapped(|ui| {
                                            widgets::badge(ui, self.tr("Неописанные DP", "Undocumented DPs"), pal.warning, pal.warning_soft);
                                            ui.label(
                                                RichText::new(self.tr(
                                                    "Эти DP пришли от устройства локально, но отсутствуют в облачной схеме — вероятно, скрытые или сервисные.",
                                                    "These DPs came from the device locally but are missing from the cloud schema — likely hidden or service data points.",
                                                ))
                                                .color(pal.text)
                                                .font(theme::font_regular(12.0)),
                                            );
                                        });
                                        ui.add_space(4.0);
                                        for (k, v) in &hidden {
                                            let s = serde_json::to_string(v).unwrap_or_default();
                                            ui.horizontal_wrapped(|ui| {
                                                widgets::badge(ui, &format!("DP {k}"), pal.warning, pal.warning_soft);
                                                widgets::muted(ui, &pal, &s);
                                                widgets::copy_button(ui, &pal, &s, self.tr("Копировать", "Copy"));
                                            });
                                        }
                                        ui.add_space(4.0);
                                        widgets::copy_button(ui, &pal, &json, self.tr("Копировать JSON скрытых DP", "Copy undocumented DP JSON"));
                                    });
                                ui.add_space(6.0);
                            }

                            // Response
                            ui.label(RichText::new(self.tr("Расшифрованный ответ устройства", "Decoded device response")).color(pal.muted).font(theme::font_medium(12.0)));
                            ui.add_space(2.0);
                            match &session.result.response {
                                Some(v) => code_block(ui, &pal, &exports::pretty_json(v), 8),
                                None => {
                                    widgets::muted(ui, &pal, self.tr("Пустой ответ (ACK без данных).", "Empty response (ACK without payload)."));
                                }
                            }
                            ui.add_space(8.0);

                            // Frames
                            ui.label(RichText::new(self.tr("Кадры протокола", "Protocol frames")).color(pal.muted).font(theme::font_medium(12.0)));
                            ui.add_space(2.0);
                            for (fi, f) in session.result.exchange.frames.iter().enumerate() {
                                Frame::new()
                                    .fill(pal.card_alt)
                                    .stroke(Stroke::new(1.0_f32, pal.border))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            let (dir_text, fg, bg) = if f.dir == "tx" {
                                                (self.tr("ОТПРАВКА", "SEND"), pal.accent, pal.accent_soft)
                                            } else {
                                                (self.tr("ОТВЕТ", "RECV"), pal.success, pal.success_soft)
                                            };
                                            widgets::badge(ui, &format!("{} {}", fi + 1, dir_text), fg, bg);
                                            ui.label(RichText::new(format!("{} ({})", f.cmd_name, f.cmd.map(|c| c.to_string()).unwrap_or_else(|| "?".into()))).color(pal.text).font(theme::font_semibold(13.0)));
                                            widgets::muted(ui, &pal, &format!("seq={} · len={} B · {} · {}", f.seqno.map(|s| s.to_string()).unwrap_or_else(|| "?".into()), f.length_bytes, f.prefix.clone().unwrap_or_default(), f.t));
                                            if let Some(rc) = f.retcode {
                                                widgets::muted(ui, &pal, &format!("· retcode={rc}"));
                                            }
                                        });
                                        ui.add_space(2.0);
                                        ui.horizontal(|ui| {
                                            widgets::copy_button(ui, &pal, &f.frame_hex, self.tr("Копировать кадр (hex)", "Copy frame (hex)"));
                                            if !f.body_hex.is_empty() && f.body_hex != "…" {
                                                widgets::copy_button(ui, &pal, &f.body_hex, self.tr("Копировать тело (hex)", "Copy body (hex)"));
                                            }
                                        });
                                        Frame::new().fill(pal.code_bg).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(Label::new(RichText::new(&f.frame_hex).color(pal.muted).font(theme::font_mono(11.0))).wrap());
                                        });
                                    });
                                ui.add_space(4.0);
                            }

                            // Notes
                            if !session.result.exchange.notes.is_empty() {
                                ui.add_space(2.0);
                                ui.label(RichText::new(self.tr("Заметки", "Notes")).color(pal.muted).font(theme::font_medium(12.0)));
                                for n in &session.result.exchange.notes {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("· [{}] {} ({})", n.t, note_text(lang, &n.kind), n.kind))
                                                .color(pal.muted)
                                                .font(theme::font_regular(12.0)),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                        });
                });
            ui.add_space(8.0);
        }
    }
}
