//! Built-in dictionary of common Tuya DP codes, categories and enum values.
//! Used for human-readable "decoding" of the cloud schema.

use crate::i18n::{pick, Lang};
use crate::models::SchemaItem;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Label {
    ru: String,
    en: String,
}

impl Label {
    fn get(&self, lang: Lang) -> &str {
        match lang {
            Lang::Ru => &self.ru,
            Lang::En => &self.en,
        }
    }
}

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    codes: HashMap<String, Label>,
    #[serde(default)]
    categories: HashMap<String, Label>,
    #[serde(default)]
    enum_values: HashMap<String, Label>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str::<Catalog>(include_str!("../resources/dp_catalog.json")).unwrap_or(Catalog {
            codes: HashMap::new(),
            categories: HashMap::new(),
            enum_values: HashMap::new(),
        })
    })
}

pub fn humanize_code(code: &str) -> String {
    let mut out = String::new();
    for (i, part) in code.split('_').filter(|p| !p.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        code.to_string()
    } else {
        out
    }
}

/// Localized description for a DP code, or `None` if the code is not in the catalog.
pub fn code_description(lang: Lang, code: &str) -> Option<&'static str> {
    catalog().codes.get(code).map(|l| match lang {
        Lang::Ru => l.ru.as_str(),
        Lang::En => l.en.as_str(),
    })
}

pub fn category_label(lang: Lang, category: &str) -> String {
    if category.trim().is_empty() {
        return "-".to_string();
    }
    if let Some(l) = catalog().categories.get(category) {
        return format!("{} ({})", l.get(lang), category);
    }
    let c = category.trim().to_ascii_lowercase();
    let extra = match c.as_str() {
        "infrared_ac" => Some(pick(lang, "ИК-кондиционер", "IR air conditioner")),
        "infrared_tv" => Some(pick(lang, "ИК-телевизор", "IR TV")),
        "infrared_stb" => Some(pick(lang, "ИК-приставка", "IR set-top box")),
        "infrared_box" => Some(pick(lang, "ИК-ТВ-приставка", "IR TV box")),
        "infrared_dvd" => Some(pick(lang, "ИК-DVD-плеер", "IR DVD player")),
        "infrared_projector" => Some(pick(lang, "ИК-проектор", "IR projector")),
        "infrared_fan" => Some(pick(lang, "ИК-вентилятор", "IR fan")),
        "infrared_light" => Some(pick(lang, "ИК-светильник", "IR light")),
        "infrared_heater" => Some(pick(lang, "ИК-обогреватель", "IR heater")),
        "infrared_water_heater" => Some(pick(lang, "ИК-водонагреватель", "IR water heater")),
        "infrared_air_purifier" => Some(pick(lang, "ИК-очиститель воздуха", "IR air purifier")),
        "infrared_audio" | "infrared_amplifier" => Some(pick(lang, "ИК-аудиосистема", "IR audio system")),
        "infrared_sweeper" => Some(pick(lang, "ИК-робот-пылесос", "IR robot vacuum")),
        "wnykq" => Some(pick(lang, "ИК/RF-пульт", "IR/RF remote")),
        "wg2" | "wg" | "zg" => Some(pick(lang, "Zigbee-шлюз", "Zigbee gateway")),
        _ if c.starts_with("infrared") => Some(pick(lang, "ИК-устройство", "IR device")),
        _ => None,
    };
    match extra {
        Some(label) => format!("{label} ({category})"),
        None => category.to_string(),
    }
}

pub fn enum_value_label(lang: Lang, value: &str) -> Option<&'static str> {
    catalog().enum_values.get(value).map(|l| match lang {
        Lang::Ru => l.ru.as_str(),
        Lang::En => l.en.as_str(),
    })
}

fn fmt_number(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 {
        format!("{}", n.round() as i64)
    } else {
        let s = format!("{n:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn append_unit(mut text: String, unit: &str) -> String {
    if unit.is_empty() {
        return text;
    }
    if unit == "%" {
        text.push('%');
    } else {
        text.push(' ');
        text.push_str(unit);
    }
    text
}

/// Human-readable value, taking scale/unit from the DP specification into account.
pub fn format_value_typed(lang: Lang, item: &SchemaItem, value: &Value) -> String {
    let type_l = item.type_lower();
    let values = &item.values;
    match value {
        Value::Null => "—".to_string(),
        Value::Bool(b) => match (lang, *b) {
            (Lang::Ru, true) => "Да".to_string(),
            (Lang::Ru, false) => "Нет".to_string(),
            (Lang::En, true) => "Yes".to_string(),
            (Lang::En, false) => "No".to_string(),
        },
        Value::Number(n) => {
            if type_l == "integer" || type_l == "value" || type_l.is_empty() {
                let scale = values.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 9.0) as i32;
                let unit = values.get("unit").and_then(|v| v.as_str()).unwrap_or("");
                let raw = n.as_f64().unwrap_or(0.0);
                let scaled = raw / 10f64.powi(scale);
                append_unit(fmt_number(scaled), unit)
            } else {
                fmt_number(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => {
            if type_l == "enum" {
                match enum_value_label(lang, s) {
                    Some(label) => format!("{} ({})", label, s),
                    None => s.clone(),
                }
            } else {
                s.clone()
            }
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// Short description of the allowed range/format of a DP, from its `values` specification.
pub fn value_spec_summary(lang: Lang, item: &SchemaItem) -> String {
    let type_l = item.type_lower();
    let values = &item.values;
    let mut parts: Vec<String> = Vec::new();

    if let Some(range) = values.get("range").and_then(|v| v.as_array()) {
        let opts: Vec<String> = range
            .iter()
            .map(|v| match v {
                Value::String(s) => match enum_value_label(lang, s) {
                    Some(l) => format!("{s} — {l}"),
                    None => s.clone(),
                },
                other => other.to_string(),
            })
            .collect();
        if !opts.is_empty() {
            return opts.join(", ");
        }
    }

    let unit = values.get("unit").and_then(|v| v.as_str()).unwrap_or("");
    let scale = values.get("scale").and_then(|v| v.as_f64());
    let has_min = values.get("min").is_some();
    let has_max = values.get("max").is_some();
    if has_min || has_max {
        let min = values.get("min").map(|v| v.to_string()).unwrap_or_else(|| "…".into());
        let max = values.get("max").map(|v| v.to_string()).unwrap_or_else(|| "…".into());
        let text = match (scale, unit.is_empty()) {
            (Some(sc), false) if sc > 0.0 => {
                let m = values.get("min").and_then(|v| v.as_f64()).map(|n| fmt_number(n / 10f64.powi(sc as i32))).unwrap_or(min.clone());
                let x = values.get("max").and_then(|v| v.as_f64()).map(|n| fmt_number(n / 10f64.powi(sc as i32))).unwrap_or(max.clone());
                append_unit(format!("{m}…{x}"), unit)
            }
            (_, false) => append_unit(format!("{min}…{max}"), unit),
            (_, true) => format!("{min}…{max}"),
        };
        parts.push(text);
    }
    if let Some(step) = values.get("step").and_then(|v| v.as_f64()) {
        parts.push(format!("{} {step}", crate::i18n::pick(lang, "шаг", "step")));
    }
    if let Some(sc) = scale {
        if sc > 0.0 {
            parts.push(format!("{} {sc}", crate::i18n::pick(lang, "масштаб", "scale")));
        }
    }
    if let Some(maxlen) = values.get("maxlen").and_then(|v| v.as_u64()) {
        parts.push(format!("{} {maxlen} {}", crate::i18n::pick(lang, "до", "up to"), crate::i18n::pick(lang, "симв.", "chars")));
    }
    if parts.is_empty() {
        match type_l.as_str() {
            "boolean" => "true / false".to_string(),
            "json" => values
                .get("type")
                .and_then(|v| v.as_str())
                .map(|t| format!("JSON ({t})"))
                .unwrap_or_else(|| "JSON".to_string()),
            "raw" => crate::i18n::pick(lang, "hex / base64", "hex / base64").to_string(),
            "string" => crate::i18n::pick(lang, "строка", "string").to_string(),
            _ => "—".to_string(),
        }
    } else {
        parts.join(", ")
    }
}

pub fn short_type(lang: Lang, item: &SchemaItem) -> String {
    let t = item.type_label();
    if t.is_empty() {
        return "—".to_string();
    }
    match t.to_ascii_lowercase().as_str() {
        "boolean" => crate::i18n::pick(lang, "Логический", "Boolean").to_string(),
        "integer" => crate::i18n::pick(lang, "Целое", "Integer").to_string(),
        "enum" => crate::i18n::pick(lang, "Перечисление", "Enum").to_string(),
        "string" => crate::i18n::pick(lang, "Строка", "String").to_string(),
        "json" => "JSON".to_string(),
        "raw" => "Raw".to_string(),
        "value" => crate::i18n::pick(lang, "Число", "Number").to_string(),
        other => other.to_string(),
    }
}

pub fn access_label(lang: Lang, item: &SchemaItem) -> String {
    match (item.in_status, item.in_functions) {
        (true, true) => crate::i18n::pick(lang, "Чтение / запись", "Read / write").to_string(),
        (true, false) => crate::i18n::pick(lang, "Только чтение", "Read only").to_string(),
        (false, true) => crate::i18n::pick(lang, "Запись", "Write").to_string(),
        (false, false) => "—".to_string(),
    }
}

/// Suggestion for cloud command values based on the type (used for hints/placeholders).
pub fn value_placeholder(lang: Lang, item: &SchemaItem) -> String {
    let t = item.type_lower();
    let values = &item.values;
    match t.as_str() {
        "boolean" => "true / false".to_string(),
        "integer" | "value" => {
            if let (Some(min), Some(max)) = (values.get("min"), values.get("max")) {
                format!("{min} … {max}")
            } else {
                crate::i18n::pick(lang, "целое число", "integer").to_string()
            }
        }
        "enum" => {
            if let Some(range) = values.get("range").and_then(|v| v.as_array()) {
                range.iter().map(|v| v.as_str().unwrap_or("?").to_string()).collect::<Vec<_>>().join(" | ")
            } else {
                crate::i18n::pick(lang, "значение из списка", "enum value").to_string()
            }
        }
        "string" => crate::i18n::pick(lang, "текст", "text").to_string(),
        "json" => "JSON ({\"h\":0,\"s\":0,\"v\":0})".to_string(),
        _ => crate::i18n::pick(lang, "значение", "value").to_string(),
    }
}
