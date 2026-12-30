//! Tiny localization layer. Russian is the default; English is one switch away.

use crate::models::{BridgeErrorPayload, LocalError};
use std::sync::atomic::{AtomicU8, Ordering};

static CURRENT_LANG: AtomicU8 = AtomicU8::new(0);

/// Remember the active UI language for small shared widgets (e.g. the text field context menu).
pub fn set_current_lang(lang: Lang) {
    CURRENT_LANG.store(match lang {
        Lang::Ru => 0,
        Lang::En => 1,
    }, Ordering::Relaxed);
}

pub fn current_lang() -> Lang {
    if CURRENT_LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Ru }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("en") {
            Lang::En
        } else {
            Lang::Ru
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }
}

pub fn pick(lang: Lang, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

pub fn action_label(lang: Lang, action: &str) -> String {
    match action {
        "status" => pick(lang, "Запрос статуса", "Status query").into(),
        "set_value" => pick(lang, "Установка DP", "Set DP").into(),
        "set_multiple" => pick(lang, "Несколько DP", "Multiple DPs").into(),
        "updatedps" => pick(lang, "Обновление DP", "Update DPs").into(),
        "heartbeat" => pick(lang, "Heartbeat", "Heartbeat").into(),
        "detect_dps" => pick(lang, "Поиск доступных DP", "Detect available DPs").into(),
        "product" => pick(lang, "Информация о продукте", "Product info").into(),
        "monitor" => pick(lang, "Прослушивание устройства", "Live listening").into(),
        other => other.to_string(),
    }
}

pub fn cloud_error_hint(lang: Lang, hint: Option<&str>) -> Option<String> {
    let h = hint?.trim();
    if h.is_empty() {
        return None;
    }
    let msg = match h {
        "credentials" => pick(
            lang,
            "Проверьте API Access ID и API Access Secret (и правильность региона).",
            "Check the API Access ID, API Access Secret and the selected region.",
        ),
        "permission" => pick(
            lang,
            "У проекта нет нужных разрешений. В Tuya IoT Platform привяжите облачный проект к приложению (Devices → Link App Account / Authorize) и включите права IoT Core.",
            "The project lacks permissions. In Tuya IoT Platform link the cloud project to your app account and enable IoT Core permissions.",
        ),
        "token" => pick(
            lang,
            "Не удалось получить или обновить токен доступа. Повторите попытку или проверьте ключи.",
            "Could not obtain or refresh the access token. Retry or check your credentials.",
        ),
        "rate_limit" => pick(
            lang,
            "Превышен лимит запросов к облаку Tuya. Подождите минуту и повторите.",
            "Tuya Cloud rate limit reached. Wait a minute and retry.",
        ),
        "network" => pick(
            lang,
            "Нет соединения с облаком Tuya. Проверьте интернет, прокси или брандмауэр.",
            "No connection to Tuya Cloud. Check the internet connection, proxy or firewall.",
        ),
        "not_supported" => pick(
            lang,
            "Устройство не поддерживает этот запрос (например, у него нет облачной схемы DP).",
            "The device does not support this request (for example, it has no cloud DP schema).",
        ),
        "not_found" => pick(
            lang,
            "Устройство не найдено в проекте или не привязано к нему.",
            "The device was not found in the project or is not linked to it.",
        ),
        _ => return None,
    };
    Some(msg.to_string())
}

pub struct ErrorText {
    pub title: String,
    pub message: String,
    pub hint: Option<String>,
}

pub fn describe_bridge_error(lang: Lang, err: &BridgeErrorPayload) -> ErrorText {
    let title = match err.code.as_str() {
        "cloud_error" => pick(lang, "Ошибка облака Tuya", "Tuya Cloud error").to_string(),
        "cloud_network" => pick(lang, "Нет связи с облаком Tuya", "Tuya Cloud is unreachable").to_string(),
        "bad_region" => pick(lang, "Неверный регион", "Invalid region").to_string(),
        "missing_credentials" => pick(lang, "Не заполнены ключи доступа", "Missing credentials").to_string(),
        "no_ip" => pick(lang, "Неизвестен IP-адрес устройства", "Device IP address is unknown").to_string(),
        "no_key" => pick(lang, "Нет Local Key", "Local key is missing").to_string(),
        "gateway_missing" => pick(lang, "Не найден родительский шлюз устройства", "The parent gateway was not found").to_string(),
        "gateway_no_key" => pick(lang, "Нет Local Key шлюза", "Gateway local key is missing").to_string(),
        "gateway_no_ip" => pick(lang, "Неизвестен IP-адрес шлюза", "Gateway IP address is unknown").to_string(),
        "no_cid" => pick(lang, "У Zigbee-устройства нет node_id (CID)", "The Zigbee device has no node_id (CID)").to_string(),
        "bad_version" => pick(lang, "Неподдерживаемая версия протокола", "Unsupported protocol version").to_string(),
        "discover_failed" => pick(lang, "Ошибка поиска устройств в сети", "LAN discovery failed").to_string(),
        "bad_params" => pick(lang, "Некорректные параметры запроса", "Invalid request parameters").to_string(),
        "unknown_action" => pick(lang, "Неизвестное действие", "Unknown action").to_string(),
        _ => pick(lang, "Ошибка моста tinytuya", "tinytuya bridge error").to_string(),
    };
    let custom_hint = match err.code.as_str() {
        "no_ip" => Some(pick(
            lang,
            "Укажите IP-адрес устройства в настройках подключения или найдите устройство в локальной сети.",
            "Enter the device IP in the connection settings or discover the device on the local network.",
        ).to_string()),
        "no_key" => Some(pick(
            lang,
            "Обновите данные устройства из облака: Local Key приходит из Tuya Cloud.",
            "Refresh the device from the cloud: the local key comes from Tuya Cloud.",
        ).to_string()),
        "gateway_missing" => Some(pick(
            lang,
            "Дочернее устройство (Zigbee или виртуальное IR/RF) управляется через родительский шлюз (gateway_id). Обновите список устройств из облака, чтобы шлюз появился в программе.",
            "A child device (Zigbee or virtual IR/RF) is controlled through its parent gateway (gateway_id). Sync the device list from the cloud so the gateway appears in the app.",
        ).to_string()),
        "gateway_no_key" => Some(pick(
            lang,
            "Обновите карточку шлюза из облака: для связи с Zigbee-устройствами используется Local Key, IP и версия протокола шлюза.",
            "Refresh the gateway card from the cloud: Zigbee devices use the gateway's local key, IP and protocol version.",
        ).to_string()),
        "gateway_no_ip" => Some(pick(
            lang,
            "Укажите IP-адрес шлюза в его настройках подключения или найдите шлюз в локальной сети.",
            "Enter the gateway IP in its connection settings or find the gateway on the local network.",
        ).to_string()),
        "no_cid" => Some(pick(
            lang,
            "Поле node_id (CID) приходит из облака; обновите карточку дочернего устройства шлюза.",
            "The node_id (CID) comes from the cloud; refresh the gateway child card.",
        ).to_string()),
        _ => None,
    };
    let hint = custom_hint.or_else(|| cloud_error_hint(lang, err.hint.as_deref()));
    let message = if err.code == "no_ip" || err.code == "no_key" {
        hint.clone().unwrap_or_else(|| err.message.clone())
    } else if err.message.trim().is_empty() {
        title.clone()
    } else {
        err.message.clone()
    };
    ErrorText { title, message, hint }
}

/// Localized explanation for a local operation error (tuya error code, exception, no response).
pub fn local_error_text(lang: Lang, err: &LocalError) -> String {
    match err.error_type.as_str() {
        "tuya" => {
            let code = err.err.as_deref().unwrap_or("");
            let text = match code {
                "901" => pick(lang, "Сетевая ошибка: не удалось подключиться к устройству", "Network error: unable to connect to the device"),
                "902" => pick(lang, "Таймаут ожидания ответа устройства", "Timeout waiting for the device"),
                "903" => pick(lang, "Значение вне допустимого диапазона", "Specified value is out of range"),
                "904" => pick(lang, "Неожиданный ответ устройства: чаще всего неверный Local Key или версия протокола", "Unexpected payload from the device: usually a wrong local key or protocol version"),
                "905" => pick(lang, "Устройство недоступно в локальной сети (не в сети или другой IP)", "Device is unreachable on the local network (offline or wrong IP)"),
                "906" => pick(lang, "Устройство в неизвестном состоянии", "Device is in an unknown state"),
                "907" => pick(lang, "Функция не поддерживается устройством", "Function is not supported by the device"),
                "908" => pick(lang, "Обнаружено устройство типа device22: повторите команду", "Device22 detected: retry the command"),
                "913" => pick(lang, "Ошибка ответа облака Tuya", "Error response from Tuya Cloud"),
                "914" => pick(lang, "Проверьте Local Key и версию протокола", "Check the local key and protocol version"),
                _ => pick(lang, "Устройство вернуло ошибку", "The device returned an error"),
            };
            let mut s = text.to_string();
            if !code.is_empty() {
                s.push_str(&format!(" (Err {code})"));
            }
            s
        }
        "exception" => format!(
            "{}: {}",
            pick(lang, "Исключение при обмене с устройством", "Exception while talking to the device"),
            err.message
        ),
        "no_response" => pick(lang, "Устройство не вернуло данные (пустой ответ)", "The device returned no payload").to_string(),
        other => {
            if err.message.is_empty() {
                other.to_string()
            } else {
                err.message.clone()
            }
        }
    }
}

pub fn local_error_short(lang: Lang, err: &Option<LocalError>) -> String {
    match err {
        Some(e) => local_error_text(lang, e),
        None => String::new(),
    }
}

/// Human-readable text for a whitelisted exchange log note.
pub fn note_text(lang: Lang, kind: &str) -> String {
    match kind {
        "timeout_retry" => pick(lang, "Таймаут ожидания ответа — повторная отправка", "Response timeout — resending the request").into(),
        "network_retry" => pick(lang, "Сетевая ошибка — повторное подключение", "Network error — reconnecting").into(),
        "connect_retry" => pick(lang, "Не удалось подключиться — повторная попытка", "Connection failed — retrying").into(),
        "retry_limit" => pick(lang, "Исчерпан лимит повторов", "Retry limit exceeded").into(),
        "empty_payload" | "empty_payload_retry" => pick(lang, "Пустой ответ (ACK) — ожидание данных", "Empty payload (ACK) — waiting for data").into(),
        "session_negotiation_failed" => pick(lang, "Ошибка согласования сессионного ключа", "Session key negotiation failed").into(),
        "status_error_hint" => pick(lang, "Устройство вернуло ошибку на запрос статуса", "Device returned an error for the status request").into(),
        "decode_failed" => pick(lang, "Не удалось расшифровать ответ устройства", "Failed to decode the device response").into(),
        "device22_detected" => pick(lang, "Обнаружено устройство device22 — смена формата запроса", "Device22 detected — switching the request format").into(),
        "status_start" => pick(lang, "Начало запроса статуса", "Status request started").into(),
        _ => kind.to_string(),
    }
}

/// Localized suffix for the `hint` field inside DeviceError from non-fatal cloud calls.
pub fn device_error_text(lang: Lang, message: &str, hint: &str) -> String {
    if let Some(h) = cloud_error_hint(lang, Some(hint)) {
        format!("{message} — {h}")
    } else {
        message.to_string()
    }
}
