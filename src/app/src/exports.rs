//! Export helpers: copy-ready JSON, plain-text dumps and exchange logs.

use crate::catalog;
use crate::i18n::{action_label, local_error_text, note_text, pick, Lang};
use crate::models::{
    CacheFile, DeviceRecord, DiscoveredDevice, ExchangeSession, LocalSnapshot, SchemaItem,
};
use chrono::Local;
use serde_json::{json, Value};

pub fn now_local() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn local_value<'a>(snapshot: Option<&'a LocalSnapshot>, item: &SchemaItem) -> Option<&'a Value> {
    let snap = snapshot?;
    if let Some(v) = snap.dps.get(&item.dp) {
        return Some(v);
    }
    for code in &item.codes {
        if let Some(v) = snap.dps.get(code) {
            return Some(v);
        }
    }
    None
}

pub fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn value_to_inline(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Copy-ready JSON in tinytuya `devices.json` style (name/id/key/...).
pub fn device_short_json(device: &DeviceRecord, snapshot: Option<&LocalSnapshot>, settings: Option<&crate::models::LocalSettings>) -> String {
    let ip = effective_ip(device, None);
    let mut map = serde_json::Map::new();
    map.insert("name".into(), json!(device.name));
    map.insert("id".into(), json!(device.id));
    map.insert("key".into(), json!(device.local_key));
    map.insert("mac".into(), json!(device.mac));
    map.insert("category".into(), json!(device.category));
    map.insert("product_name".into(), json!(device.product_name));
    map.insert("product_id".into(), json!(device.product_id));
    map.insert("model".into(), json!(device.model));
    map.insert("version".into(), json!(effective_version(device, settings)));
    map.insert("ip".into(), json!(ip));
    if !device.uuid.is_empty() {
        map.insert("uuid".into(), json!(device.uuid));
    }
    if !device.sn.is_empty() {
        map.insert("sn".into(), json!(device.sn));
    }
    if device.sub {
        map.insert("sub".into(), json!(true));
        if !device.node_id.is_empty() {
            map.insert("node_id".into(), json!(device.node_id));
        }
        if !device.gateway_id.is_empty() {
            map.insert("gateway_id".into(), json!(device.gateway_id));
        }
    }
    let _ = snapshot;
    serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default()
}

pub fn effective_ip(device: &DeviceRecord, discovered: Option<&DiscoveredDevice>) -> String {
    if let Some(d) = discovered {
        if !d.ip.is_empty() {
            return d.ip.clone();
        }
    }
    if !device.ip.is_empty() {
        return device.ip.clone();
    }
    if !device.last_ip.is_empty() {
        return device.last_ip.clone();
    }
    String::new()
}

pub fn effective_version(device: &DeviceRecord, settings: Option<&crate::models::LocalSettings>) -> String {
    if let Some(s) = settings {
        if !s.version.trim().is_empty() {
            return s.version.trim().to_string();
        }
    }
    if device.version.trim().is_empty() {
        "3.3".to_string()
    } else {
        device.version.trim().to_string()
    }
}

/// Full export of one device: all cloud data, schema, raw responses and local state.
pub fn device_export_json(device: &DeviceRecord, snapshot: Option<&LocalSnapshot>, app_version: &str) -> String {
    let mut value = serde_json::to_value(device).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.insert("exported_by".into(), json!("TinyTuya UI"));
        map.insert("app_version".into(), json!(app_version));
        map.insert("exported_at".into(), json!(Local::now().to_rfc3339()));
        if let Some(s) = snapshot {
            map.insert("local_snapshot".into(), serde_json::to_value(s).unwrap_or(Value::Null));
        }
    }
    pretty_json(&value)
}

pub fn all_devices_export_json(cache: &CacheFile, app_version: &str) -> String {
    let devices: Vec<Value> = cache
        .devices
        .iter()
        .map(|d| {
            let mut v = serde_json::to_value(d).unwrap_or(Value::Null);
            if let Value::Object(map) = &mut v {
                if let Some(s) = cache.local_snapshots.get(&d.id) {
                    map.insert("local_snapshot".into(), serde_json::to_value(s).unwrap_or(Value::Null));
                }
            }
            v
        })
        .collect();
    let root = json!({
        "exported_by": "TinyTuya UI",
        "app_version": app_version,
        "exported_at": Local::now().to_rfc3339(),
        "region": cache.region,
        "fetched_at": cache.fetched_at,
        "count": devices.len(),
        "devices": devices,
        "raw_getdevices": cache.raw_getdevices,
    });
    pretty_json(&root)
}

fn schema_table_text(lang: Lang, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if device.schema.is_empty() {
        lines.push(pick(
            lang,
            "  (схема датапоинтов недоступна — устройство не вернуло её из облака)",
            "  (no DP schema available — the cloud did not return one for this device)",
        ).to_string());
        return lines;
    }
    lines.push(format!(
        "  {:<4} {:<22} {:<32} {:<10} {:<17} {:<28} {:<14} {}",
        pick(lang, "DP", "DP"),
        pick(lang, "Код", "Code"),
        pick(lang, "Описание", "Description"),
        pick(lang, "Тип", "Type"),
        pick(lang, "Доступ", "Access"),
        pick(lang, "Допустимые значения", "Allowed values"),
        pick(lang, "Облако", "Cloud"),
        pick(lang, "Локально", "Local"),
    ));
    lines.push(format!("  {}", "-".repeat(150)));
    for item in &device.schema {
        let desc = catalog::code_description(lang, &item.code)
            .map(|s| s.to_string())
            .unwrap_or_else(|| catalog::humanize_code(&item.code));
        let access = catalog::access_label(lang, item);
        let spec = catalog::value_spec_summary(lang, item);
        let cloud = device.cloud_value(item).map(|v| catalog::format_value_typed(lang, item, v)).unwrap_or_else(|| "—".into());
        let local = local_value(snapshot, item).map(|v| catalog::format_value_typed(lang, item, v)).unwrap_or_else(|| "—".into());
        lines.push(format!(
            "  {:<4} {:<22} {:<32} {:<10} {:<17} {:<28} {:<14} {}",
            item.dp,
            truncate(&item.code, 22),
            truncate(&desc, 32),
            truncate(&catalog::short_type(lang, item), 10),
            truncate(&access, 17),
            truncate(&spec, 28),
            truncate(&cloud, 14),
            local,
        ));
    }
    lines
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn device_text(lang: Lang, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>, settings: Option<&crate::models::LocalSettings>) -> String {
    let mut out: Vec<String> = Vec::new();
    out.push(format!("TinyTuya UI — {}", pick(lang, "карточка устройства", "device card")));
    out.push(format!("{}: {}", pick(lang, "Сформировано", "Generated"), now_local()));
    out.push("=".repeat(72));
    let unknown = pick(lang, "неизвестно", "unknown");
    let noname = pick(lang, "(без названия)", "(unnamed)");
    let name = if device.name.trim().is_empty() { noname } else { &device.name };
    let fields: Vec<(&str, String)> = vec![
        (pick(lang, "Название", "Name"), name.to_string()),
        ("ID", device.id.clone()),
        ("Local Key", if device.local_key.is_empty() { unknown.to_string() } else { device.local_key.clone() }),
        (pick(lang, "IP (облако)", "IP (cloud)"), if device.ip.is_empty() { unknown.to_string() } else { device.ip.clone() }),
        (pick(lang, "Последний IP", "Last IP"), if device.last_ip.is_empty() { unknown.to_string() } else { device.last_ip.clone() }),
        (pick(lang, "Версия протокола", "Protocol version"), effective_version(device, settings)),
        (pick(lang, "Категория", "Category"), format!("{} — {}", device.category, catalog::category_label(lang, &device.category))),
        (pick(lang, "Продукт", "Product"), format!("{} ({})", device.product_name, device.product_id)),
        ("Model", device.model.clone()),
        ("MAC", device.mac.clone()),
        ("UUID", device.uuid.clone()),
        ("SN", device.sn.clone()),
        (pick(lang, "Под-устройство", "Sub-device"), if device.sub { pick(lang, "да", "yes").to_string() } else { pick(lang, "нет", "no").to_string() }),
        ("node_id", device.node_id.clone()),
        ("gateway_id", device.gateway_id.clone()),
        (pick(lang, "Онлайн (облако)", "Online (cloud)"), match device.online_cloud {
            Some(true) => pick(lang, "в сети", "online").to_string(),
            Some(false) => pick(lang, "не в сети", "offline").to_string(),
            None => unknown.to_string(),
        }),
    ];
    for (k, v) in fields {
        let v = if v.trim().is_empty() { "—".to_string() } else { v };
        out.push(format!("{:<24} {}", format!("{k}:"), v));
    }
    if let Some(snap) = snapshot {
        out.push(String::new());
        out.push(format!("{}:", pick(lang, "Последний локальный опрос", "Last local poll")));
        out.push(format!(
            "  {}: {}   {}: {}   {}: {}   {}: {}",
            pick(lang, "Время", "Time"),
            snap.at,
            pick(lang, "Адрес", "Address"),
            snap.address,
            pick(lang, "Версия", "Version"),
            snap.version.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into()),
            pick(lang, "Результат", "Result"),
            if snap.ok { pick(lang, "успешно", "ok") } else { pick(lang, "ошибка", "error") },
        ));
        if let Some(err) = &snap.error {
            out.push(format!("  {}: {}", pick(lang, "Ошибка", "Error"), err));
        }
    }
    out.push(String::new());
    out.push(format!("{} ({}):", pick(lang, "Датапоинты", "Data points"), device.schema.len()));
    out.extend(schema_table_text(lang, device, snapshot));

    if !device.errors.is_empty() {
        out.push(String::new());
        out.push(format!("{}:", pick(lang, "Неполные данные из облака", "Incomplete cloud data")));
        for e in &device.errors {
            out.push(format!("  - {}: {} [{}]", e.field, e.message, e.code));
        }
    }
    out.push(String::new());
    out.join("\n")
}

pub fn schema_only_text(lang: Lang, device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) -> String {
    schema_table_text(lang, device, snapshot).join("\n")
}

pub fn schema_only_json(device: &DeviceRecord, snapshot: Option<&LocalSnapshot>) -> String {
    let items: Vec<Value> = device
        .schema
        .iter()
        .map(|item| {
            json!({
                "dp": item.dp,
                "dp_id": item.dp_id,
                "code": item.code,
                "codes": item.codes,
                "type": item.type_name,
                "values": item.values,
                "in_status": item.in_status,
                "in_functions": item.in_functions,
                "writable": item.is_writable(),
                "cloud_value": device.cloud_value(item),
                "local_value": local_value(snapshot, item),
            })
        })
        .collect();
    pretty_json(&Value::Array(items))
}

pub fn exchange_text(lang: Lang, session: &ExchangeSession) -> String {
    let mut out: Vec<String> = Vec::new();
    out.push(format!("TinyTuya UI — {}", pick(lang, "журнал обмена с устройством", "device exchange log")));
    out.push(format!("{}: {}", pick(lang, "Операция", "Operation"), action_label(lang, &session.action)));
    out.push(format!("{}: {}", pick(lang, "Время", "Time"), session.at));
    out.push(format!("{}: {}", pick(lang, "Адрес", "Target"), session.target));
    out.push(format!(
        "{}: {}",
        pick(lang, "Результат", "Result"),
        if session.ok { pick(lang, "успешно", "ok") } else { pick(lang, "ошибка", "error") }
    ));
    out.push(format!("{}: {} {}", pick(lang, "Длительность", "Duration"), session.duration_ms, pick(lang, "мс", "ms")));
    if let Some(v) = session.effective_version {
        out.push(format!("{}: {:.1} ({})", pick(lang, "Протокол", "Protocol"), v, session.effective_dev_type));
    }
    if let Some(e) = &session.error_summary {
        out.push(format!("{}: {}", pick(lang, "Ошибка", "Error"), e));
    }
    out.push("=".repeat(72));
    out.push(format!("{}:", pick(lang, "Кадры", "Frames")));
    for (i, f) in session.result.exchange.frames.iter().enumerate() {
        let dir = if f.dir == "tx" { pick(lang, "ОТПРАВКА →", "SEND →") } else { pick(lang, "← ОТВЕТ", "← RECV") };
        out.push(format!(
            "{:>2}. [{}] {}  {} ({})  seq={}  len={} B  {}",
            i + 1,
            f.t,
            dir,
            f.cmd_name,
            f.cmd.map(|c| c.to_string()).unwrap_or_else(|| "?".into()),
            f.seqno.map(|s| s.to_string()).unwrap_or_else(|| "?".into()),
            f.length_bytes,
            f.prefix.clone().unwrap_or_default(),
        ));
        out.push(format!("    {}: {}", pick(lang, "Кадр (hex)", "Frame (hex)"), f.frame_hex));
        out.push(format!("    {}: {}", pick(lang, "Тело (hex)", "Body (hex)"), f.body_hex));
    }
    if !session.result.exchange.notes.is_empty() {
        out.push(format!("{}:", pick(lang, "Заметки", "Notes")));
        for n in &session.result.exchange.notes {
            out.push(format!("  [{}] {} ({})", n.t, note_text(lang, &n.kind), n.kind));
        }
    }
    out.push(format!("{}:", pick(lang, "Ответ устройства", "Device response")));
    match &session.result.response {
        Some(v) => out.push(pretty_json(v)),
        None => out.push("—".into()),
    }
    out.join("\n")
}

pub fn exchange_json(session: &ExchangeSession) -> String {
    pretty_json(&serde_json::to_value(session).unwrap_or(Value::Null))
}

pub fn cloud_logs_text(lang: Lang, device: &DeviceRecord, logs: &[Value]) -> String {
    let mut out = Vec::new();
    out.push(format!("TinyTuya UI — {}: {}", pick(lang, "журнал облака", "cloud activity log"), device.name));
    out.push(format!("ID: {}", device.id));
    out.push("=".repeat(72));
    if logs.is_empty() {
        out.push(pick(lang, "Событий нет", "No events").to_string());
    }
    for (i, log) in logs.iter().enumerate() {
        let ts = log.get("event_time").and_then(|v| v.as_i64()).unwrap_or(0);
        let time = chrono::DateTime::from_timestamp_millis(ts).map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_else(|| ts.to_string());
        let ev = log.get("event_type").map(value_to_inline).unwrap_or_default();
        let data = log.get("event_data").map(value_to_inline).unwrap_or_default();
        out.push(format!("{:>3}. [{}] {}: {}  {}", i + 1, time, pick(lang, "тип", "type"), ev, data));
    }
    out.join("\n")
}

pub fn discovered_text(lang: Lang, devices: &[DiscoveredDevice], at: &str) -> String {
    let mut out = Vec::new();
    out.push(format!("TinyTuya UI — {} ({})", pick(lang, "устройства в локальной сети", "devices on the local network"), at));
    if devices.is_empty() {
        out.push(pick(lang, "Устройства не найдены", "No devices found").to_string());
    }
    for d in devices {
        out.push(format!(
            "{:<24} IP {:<15} v{:<4} {} {}",
            d.name,
            d.ip,
            if d.version.is_empty() { "?" } else { &d.version },
            d.id,
            d.product_key
        ));
    }
    out.join("\n")
}

// Re-export used by views.
pub fn local_error_summary(lang: Lang, err: &Option<crate::models::LocalError>) -> Option<String> {
    err.as_ref().map(|e| local_error_text(lang, e))
}

// ---------------------------------------------------------------------------
// Hidden / undocumented DPs
// ---------------------------------------------------------------------------

/// DP values returned by a local operation (normalised `dps` map).
pub fn result_dps(result: &crate::models::LocalResult) -> std::collections::HashMap<String, Value> {
    if !result.dps.is_empty() {
        return result.dps.clone();
    }
    let mut out = std::collections::HashMap::new();
    let Some(resp) = &result.response else { return out };
    let map = resp
        .get("dps")
        .and_then(|v| v.as_object())
        .or_else(|| resp.get("data").and_then(|d| d.get("dps")).and_then(|v| v.as_object()));
    if let Some(map) = map {
        for (k, v) in map {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn schema_known_keys(device: &DeviceRecord) -> std::collections::HashSet<String> {
    let mut known = std::collections::HashSet::new();
    for item in &device.schema {
        if !item.dp.trim().is_empty() {
            known.insert(item.dp.trim().to_string());
        }
        if let Some(id) = item.dp_id {
            known.insert(id.to_string());
        }
        for code in std::iter::once(&item.code).chain(item.codes.iter()) {
            if !code.trim().is_empty() {
                known.insert(code.trim().to_string());
            }
        }
    }
    known
}

/// Keys in a local `dps` map that are not described by the cloud DP schema.
pub fn hidden_dps(device: &DeviceRecord, dps: &std::collections::HashMap<String, Value>) -> Vec<(String, Value)> {
    let known = schema_known_keys(device);
    let mut out: Vec<(String, Value)> = dps
        .iter()
        .filter(|(k, _)| !known.contains(k.trim()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    out.sort_by_key(|(k, _)| {
        k.trim()
            .parse::<i64>()
            .map(|n| (0i64, n, k.clone()))
            .unwrap_or((1, 0, k.clone()))
    });
    out
}

pub fn is_hidden_dp(device: &DeviceRecord, dp: &str) -> bool {
    !schema_known_keys(device).contains(dp.trim())
}

// ---------------------------------------------------------------------------
// Generator helpers (Zigbee2MQTT external converter, localtuya, tuya-local)
// ---------------------------------------------------------------------------

fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_string()
}

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn yaml_str(s: &str) -> String {
    js_str(&one_line(s))
}

fn fmt_number(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if (v - v.round()).abs() < 1e-9 {
        return format!("{}", v.round() as i64);
    }
    let mut s = format!("{:.6}", v);
    while s.contains('.') && s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

fn item_dp_number(item: &SchemaItem) -> Option<i64> {
    item.dp_id.or_else(|| item.dp.trim().parse::<i64>().ok())
}

fn item_scale(item: &SchemaItem) -> i32 {
    item.values
        .get("scale")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .clamp(-9, 9) as i32
}

fn item_min(item: &SchemaItem) -> Option<f64> {
    item.values.get("min").and_then(|v| v.as_f64())
}

fn item_max(item: &SchemaItem) -> Option<f64> {
    item.values.get("max").and_then(|v| v.as_f64())
}

fn item_step(item: &SchemaItem) -> Option<f64> {
    item.values.get("step").and_then(|v| v.as_f64())
}

fn item_unit(item: &SchemaItem) -> Option<String> {
    item.values
        .get("unit")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn item_enum_values(item: &SchemaItem) -> Vec<String> {
    item.values
        .get("range")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

fn z2m_prop_name(item: &SchemaItem, used: &mut std::collections::HashSet<String>) -> String {
    let raw = item.code.trim();
    let mut name: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if name.is_empty() {
        name = format!("dp_{}", item.dp);
    }
    if name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        name = format!("dp_{name}");
    }
    const RESERVED: &[&str] = &[
        "default", "class", "function", "var", "let", "const", "new", "delete", "in", "of", "for",
        "if", "else", "return", "switch", "case", "break", "continue", "this", "super", "import",
        "export", "from", "as", "true", "false", "null", "void", "typeof", "instanceof", "do",
        "while", "try", "catch", "finally", "throw", "yield", "await", "async", "static", "enum",
        "extends", "implements", "interface", "package", "private", "protected", "public",
    ];
    if RESERVED.contains(&name.as_str()) {
        name.push_str("_dp");
    }
    if used.contains(&name) {
        name = format!("{name}_dp{}", item.dp);
    }
    let mut candidate = name.clone();
    let mut n = 2;
    while used.contains(&candidate) {
        candidate = format!("{name}_{n}");
        n += 1;
    }
    used.insert(candidate.clone());
    candidate
}

fn z2m_converter_expr(item: &SchemaItem, scale: i32) -> String {
    let type_l = item.type_lower();
    match type_l.as_str() {
        "boolean" => "tuya.valueConverter.trueFalse1".to_string(),
        "integer" | "value" => match scale {
            0 => "tuya.valueConverter.raw".to_string(),
            1 => "tuya.valueConverter.divideBy10".to_string(),
            2 => "tuya.valueConverter.divideBy100".to_string(),
            3 => "tuya.valueConverter.divideBy1000".to_string(),
            s if s > 3 => {
                let mut factor = 1.0_f64;
                for _ in 0..s {
                    factor *= 10.0;
                }
                let f = fmt_number(factor);
                format!("{{from: (v) => v / {f}, to: (v) => Math.round(v * {f})}}")
            }
            s => {
                let mut factor = 1.0_f64;
                for _ in 0..(-s) {
                    factor *= 10.0;
                }
                let f = fmt_number(factor);
                format!("{{from: (v) => v * {f}, to: (v) => Math.round(v / {f})}}")
            }
        },
        _ => "tuya.valueConverter.raw".to_string(),
    }
}

fn z2m_expose(item: &SchemaItem, name: &str, lang: Lang, dp: i64) -> String {
    let type_l = item.type_lower();
    let access = if item.is_writable() { "ea.STATE_SET" } else { "ea.STATE" };
    let desc = catalog::code_description(lang, &item.code)
        .map(|s| s.to_string())
        .unwrap_or_else(|| catalog::humanize_code(&item.code));
    let description = one_line(&format!("DP {dp} ({}) — {}", item.code, desc));
    let scale = item_scale(item);
    let div = 10_f64.powi(scale);
    match type_l.as_str() {
        "boolean" => format!(
            "        e.binary({}, {}, true, false).withDescription({}),",
            js_str(name),
            access,
            js_str(&description)
        ),
        "integer" | "value" => {
            let mut line = format!("        e.numeric({}, {})", js_str(name), access);
            if let Some(min) = item_min(item) {
                line.push_str(&format!(".withValueMin({})", fmt_number(min / div)));
            }
            if let Some(max) = item_max(item) {
                line.push_str(&format!(".withValueMax({})", fmt_number(max / div)));
            }
            if let Some(step) = item_step(item) {
                let step = if scale == 0 { step } else { step / div };
                if step > 0.0 {
                    line.push_str(&format!(".withValueStep({})", fmt_number(step)));
                }
            }
            if let Some(unit) = item_unit(item) {
                line.push_str(&format!(".withUnit({})", js_str(&unit)));
            }
            line.push_str(&format!(".withDescription({}),", js_str(&description)));
            line
        }
        "enum" => {
            let values = item_enum_values(item);
            if values.is_empty() {
                return format!(
                    "        // {}: enum without cloud values — raw numeric value\n        e.numeric({}, {}).withDescription({}),",
                    one_line(&item.code),
                    js_str(name),
                    access,
                    js_str(&description)
                );
            }
            let list = values.iter().map(|v| js_str(v)).collect::<Vec<_>>().join(", ");
            format!(
                "        e.enum({}, {}, [{}]).withDescription({}),",
                js_str(name),
                access,
                list,
                js_str(&description)
            )
        }
        "string" | "json" => format!(
            "        e.text({}, {}).withDescription({}),",
            js_str(name),
            access,
            js_str(&description)
        ),
        _ => format!(
            "        e.text({}, {}).withDescription({}),",
            js_str(name),
            access,
            js_str(&description)
        ),
    }
}

fn z2m_datapoint_line(item: &SchemaItem, name: &str, lang: Lang, dp: i64) -> String {
    let type_l = item.type_lower();
    let scale = item_scale(item);
    let desc = catalog::code_description(lang, &item.code)
        .map(|s| s.to_string())
        .unwrap_or_else(|| catalog::humanize_code(&item.code));
    let mut converter = z2m_converter_expr(item, scale);
    if type_l == "enum" {
        let values = item_enum_values(item);
        if values.is_empty() {
            converter = "tuya.valueConverter.raw".to_string();
        } else {
            let pairs: Vec<String> = values
                .iter()
                .enumerate()
                .map(|(idx, v)| format!("{}: tuya.enum({})", js_str(v), idx))
                .collect();
            converter = format!("tuya.valueConverterBasic.lookup({{{}}})", pairs.join(", "));
        }
    }
    if type_l == "integer" || type_l == "value" {
        if scale != 0 {
            // A short comment keeps track of the cloud scaling.
            return format!(
                "            // DP {dp} {} (scale {scale}, {}: {}): raw = value × {}\n            [{dp}, {}, {converter}],",
                item.code,
                pick(lang, "описание", "description"),
                desc,
                10_f64.powi(scale),
                js_str(name)
            );
        }
    }
    format!(
        "            // DP {dp} {}: {}\n            [{dp}, {}, {converter}],",
        item.code,
        desc,
        js_str(name)
    )
}

/// Generate a modern Zigbee2MQTT external converter (ES module, `.mjs`).
pub fn zigbee2mqtt_converter(device: &DeviceRecord, lang: Lang) -> String {
    let mut out = String::new();
    let name = if device.name.trim().is_empty() { device.id.as_str() } else { device.name.trim() };
    let product = if device.product_name.trim().is_empty() { name } else { device.product_name.trim() };
    let model = if device.product_id.trim().is_empty() { device.id.trim() } else { device.product_id.trim() };
    let model_id = if device.model.trim().is_empty() { "TS0601" } else { device.model.trim() };
    let manufacturer = if device.model.trim().is_empty() { "_TZE200_REPLACE_ME" } else { "_TZE200_REPLACE_ME" };
    out.push_str(&format!(
        "// TinyTuya UI — {} Zigbee2MQTT (tuya.tz / tuya.fz)\n",
        pick(lang, "заготовка внешнего конвертера", "external converter template")
    ));
    out.push_str(&format!("// {}: {} ({})\n", pick(lang, "Устройство", "Device"), one_line(name), device.id));
    out.push_str(&format!("// CID (node_id): {}\n", if device.node_id.is_empty() { "—" } else { device.node_id.as_str() }));
    out.push_str(&format!(
        "// {}\n",
        pick(
            lang,
            "Положите файл в <zigbee2mqtt>/external_converters/<имя>.mjs и включите advanced.enable_external_js: true (Z2M 2.11+).",
            "Put this file into <zigbee2mqtt>/external_converters/<name>.mjs and enable advanced.enable_external_js: true (Z2M 2.11+)."
        )
    ));
    out.push_str(&format!(
        "// TODO: {} manufacturerName из лога интервью Zigbee2MQTT (сейчас заглушка {}).\n",
        pick(lang, "подставьте", "replace"),
        manufacturer
    ));
    out.push_str("//\n");
    out.push_str("// Generated from the Tuya Cloud DP schema.\n\n");
    out.push_str("import * as tuya from 'zigbee-herdsman-converters/lib/tuya';\n");
    out.push_str("import * as exposes from 'zigbee-herdsman-converters/lib/exposes';\n\n");
    out.push_str("const e = exposes.presets;\n");
    out.push_str("const ea = exposes.access;\n\n");
    out.push_str("const definition = {\n");
    out.push_str("    fingerprint: [\n");
    out.push_str(&format!("        {{modelID: '{}', manufacturerName: '{}'}},\n", model_id.replace('\'', "\\'"), manufacturer));
    out.push_str("    ],\n");
    out.push_str(&format!("    model: {},\n", js_str(model)));
    out.push_str("    vendor: 'Tuya',\n");
    out.push_str(&format!("    description: {},\n", js_str(product)));
    out.push_str("    extend: [tuya.modernExtend.tuyaBase({dp: true})],\n");
    out.push_str("    exposes: [\n");

    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut mapped: Vec<(i64, String)> = Vec::new();
    if device.schema.is_empty() {
        out.push_str("        // ");
        out.push_str(pick(
            lang,
            "Схема DP из облака пуста — добавьте exposes и tuyaDatapoints вручную.",
            "The cloud DP schema is empty — add exposes and tuyaDatapoints manually.",
        ));
        out.push('\n');
    }
    for item in &device.schema {
        let Some(dp) = item_dp_number(item) else {
            out.push_str(&format!(
                "        // {}: {} — {}\n",
                one_line(&item.dp),
                one_line(&item.code),
                pick(lang, "нечисловой DP, пропущен", "non-numeric DP, skipped")
            ));
            continue;
        };
        let prop = z2m_prop_name(item, &mut used);
        out.push_str(&z2m_expose(item, &prop, lang, dp));
        out.push('\n');
        mapped.push((dp, prop));
    }
    out.push_str("    ],\n");
    out.push_str("    meta: {\n");
    out.push_str("        tuyaDatapoints: [\n");
    for item in &device.schema {
        let Some(dp) = item_dp_number(item) else { continue };
        let Some((_, prop)) = mapped.iter().find(|(d, _)| *d == dp) else { continue };
        out.push_str(&z2m_datapoint_line(item, prop, lang, dp));
        out.push('\n');
    }
    out.push_str("        ],\n");
    out.push_str("    },\n");
    out.push_str("};\n\n");
    out.push_str("export default definition;\n");
    out
}

/// Generate a YAML block for the classic localtuya integration.
pub fn localtuya_yaml(device: &DeviceRecord, ip: &str, local_key: &str, version: &str, lang: Lang) -> String {
    let mut out = String::new();
    let name = if device.name.trim().is_empty() { device.id.as_str() } else { device.name.trim() };
    let version = if version.trim().is_empty() { "3.3" } else { version.trim() };
    out.push_str(&format!(
        "# TinyTuya UI — {} localtuya (configuration.yaml)\n",
        pick(lang, "заготовка YAML для", "YAML template for")
    ));
    out.push_str(&format!("# {}: {} ({})\n", pick(lang, "Устройство", "Device"), one_line(name), device.id));
    out.push_str(&format!(
        "# {}\n",
        pick(
            lang,
            "Вставьте блок ниже в configuration.yaml (в существующий ключ localtuya: как элемент списка) и перезапустите Home Assistant.",
            "Insert the block below into configuration.yaml (under the existing localtuya: key as a list item) and restart Home Assistant."
        )
    ));
    if device.via_gateway() {
        let child_kind = if device.is_ir_virtual_category() {
            pick(lang, "Виртуальное IR/RF-устройство (не Zigbee)", "Virtual IR/RF device (not Zigbee)")
        } else {
            pick(lang, "Zigbee-устройство", "Zigbee device")
        };
        out.push_str(&format!(
            "# {} (gateway_id: {}, node_id: {}): localtuya {}.\n",
            child_kind,
            device.gateway_id,
            device.node_id,
            pick(lang, "не адресует дочерние устройства шлюза по CID — используйте tuya-local или Z2M-конвертер", "does not address gateway children by CID — use tuya-local or the Z2M converter")
        ));
        out.push_str(&format!(
            "# {}: below are the parent gateway host/key/version for reference.\n",
            pick(lang, "Для справки указаны IP/ключ/версия родительского шлюза", "The parent gateway IP/key/version are shown for reference")
        ));
    }
    out.push_str("localtuya:\n");
    out.push_str(&format!("  - host: {}\n", yaml_str(ip)));
    out.push_str(&format!("    device_id: {}\n", yaml_str(&device.id)));
    out.push_str(&format!("    local_key: {}\n", yaml_str(local_key)));
    out.push_str(&format!("    friendly_name: {}\n", yaml_str(name)));
    out.push_str(&format!("    protocol_version: {}\n", yaml_str(version)));
    out.push_str("    entities:\n");
    if device.schema.is_empty() {
        out.push_str(&format!("      # {}\n", pick(lang, "Схема DP из облака пуста — добавьте сущности вручную.", "The cloud DP schema is empty — add entities manually.")));
        out.push_str("      []\n");
        return out;
    }
    for item in &device.schema {
        let Some(dp) = item_dp_number(item) else {
            out.push_str(&format!("      # {}: {} — {}\n", one_line(&item.dp), one_line(&item.code), pick(lang, "нечисловой DP, пропущен", "non-numeric DP, skipped")));
            continue;
        };
        let type_l = item.type_lower();
        let desc = catalog::code_description(lang, &item.code)
            .map(|s| s.to_string())
            .unwrap_or_else(|| catalog::humanize_code(&item.code));
        let friendly = format!("{} · {} ({})", name, desc, item.code);
        out.push_str(&format!("      # DP {dp}: {} [{}]\n", one_line(&item.code), item.type_label()));
        match type_l.as_str() {
            "boolean" if item.is_writable() => {
                out.push_str("      - platform: switch\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
            }
            "boolean" => {
                out.push_str("      - platform: binary_sensor\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
            }
            "integer" | "value" if item.is_writable() => {
                out.push_str("      - platform: number\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
                if let Some(min) = item_min(item) {
                    out.push_str(&format!("        min_value: {}\n", fmt_number(min)));
                }
                if let Some(max) = item_max(item) {
                    out.push_str(&format!("        max_value: {}\n", fmt_number(max)));
                }
                if let Some(step) = item_step(item) {
                    out.push_str(&format!("        stepsize_value: {}\n", fmt_number(step)));
                }
            }
            "integer" | "value" => {
                out.push_str("      - platform: sensor\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
                let scale = item_scale(item);
                if scale != 0 {
                    out.push_str(&format!("        scaling: {}\n", fmt_number(10_f64.powi(-scale))));
                }
                if let Some(unit) = item_unit(item) {
                    out.push_str(&format!("        unit_of_measurement: {}\n", yaml_str(&unit)));
                }
            }
            "enum" if item.is_writable() => {
                let options = item_enum_values(item);
                out.push_str("      - platform: select\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
                if !options.is_empty() {
                    out.push_str(&format!("        options: {}\n", yaml_str(&options.join(";"))));
                }
            }
            "enum" => {
                out.push_str("      - platform: sensor\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
            }
            _ if !item.is_writable() => {
                out.push_str("      - platform: sensor\n");
                out.push_str(&format!("        friendly_name: {}\n", yaml_str(&friendly)));
                out.push_str(&format!("        id: {dp}\n"));
                if let Some(unit) = item_unit(item) {
                    out.push_str(&format!("        unit_of_measurement: {}\n", yaml_str(&unit)));
                }
            }
            _ => {
                out.push_str(&format!(
                    "      # {} {}: {} — {}.\n",
                    item.code,
                    item.type_label(),
                    pick(lang, "запись строк/JSON", "string/JSON write"),
                    pick(lang, "добавьте сущность вручную или отправляйте через raw-команду", "add an entity manually or send via a raw command")
                ));
            }
        }
    }
    out
}

/// Generate a custom device YAML for make-all/tuya-local.
pub fn tuya_local_yaml(device: &DeviceRecord, lang: Lang) -> String {
    let mut out = String::new();
    let name = if device.name.trim().is_empty() { device.id.as_str() } else { device.name.trim() };
    out.push_str(&format!(
        "# TinyTuya UI — {} tuya-local (custom device)\n",
        pick(lang, "заготовка YAML для", "YAML template for")
    ));
    out.push_str(&format!("# {}: {} ({})\n", pick(lang, "Устройство", "Device"), one_line(name), device.id));
    if device.via_gateway() {
        let child_kind = if device.is_ir_virtual_category() {
            pick(lang, "Виртуальное IR/RF-устройство (не Zigbee)", "Virtual IR/RF device (not Zigbee)")
        } else {
            pick(lang, "Zigbee-устройство", "Zigbee device")
        };
        out.push_str(&format!(
            "# {}: gateway_id={}, node_id (CID)={}\n",
            child_kind,
            device.gateway_id,
            device.node_id
        ));
    }
    out.push_str(&format!(
        "# {}\n",
        pick(
            lang,
            "Сохраните файл в custom_components/tuya_local/devices/<имя>.yaml и перезагрузите интеграцию tuya-local.",
            "Save this file as custom_components/tuya_local/devices/<name>.yaml and reload the tuya-local integration."
        )
    ));
    out.push_str(&format!("# {}\n", pick(lang, "Проверьте имена сущностей, единицы и диапазоны перед использованием.", "Review entity names, units and ranges before use.")));
    out.push_str(&format!("name: {}\n", yaml_str(name)));
    if !device.product_id.trim().is_empty() || !device.product_name.trim().is_empty() || !device.model.trim().is_empty() {
        out.push_str("products:\n");
        out.push_str(&format!("  - id: {}\n", yaml_str(if device.product_id.trim().is_empty() { device.id.as_str() } else { device.product_id.trim() })));
        if !device.product_name.trim().is_empty() {
            out.push_str(&format!("    model: {}\n", yaml_str(device.product_name.trim())));
        }
        if !device.model.trim().is_empty() {
            out.push_str(&format!("    model_id: {}\n", yaml_str(device.model.trim())));
        }
    } else {
        out.push_str("# products:\n#   - id: <product_id из облака>\n");
    }
    out.push_str("entities:\n");
    if device.schema.is_empty() {
        out.push_str(&format!("  # {}\n", pick(lang, "Схема DP из облака пуста — добавьте сущности вручную.", "The cloud DP schema is empty — add entities manually.")));
        out.push_str("  []\n");
        return out;
    }
    let scale = |item: &SchemaItem| item_scale(item);
    let div = |item: &SchemaItem| 10_f64.powi(scale(item));
    for item in &device.schema {
        let Some(dp) = item_dp_number(item) else {
            out.push_str(&format!("  # {}: {} — {}\n", one_line(&item.dp), one_line(&item.code), pick(lang, "нечисловой DP, пропущен", "non-numeric DP, skipped")));
            continue;
        };
        let type_l = item.type_lower();
        let desc = catalog::code_description(lang, &item.code)
            .map(|s| s.to_string())
            .unwrap_or_else(|| catalog::humanize_code(&item.code));
        let desc = one_line(&format!("{} ({})", desc, item.code));
        out.push_str(&format!("  # DP {dp}: {} [{}]\n", one_line(&item.code), item.type_label()));
        match type_l.as_str() {
            "boolean" if item.is_writable() => {
                out.push_str("  - entity: switch\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: boolean\n        name: switch\n"));
            }
            "boolean" => {
                out.push_str("  - entity: binary_sensor\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: boolean\n        name: sensor\n"));
            }
            "integer" | "value" if item.is_writable() => {
                out.push_str("  - entity: number\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    category: config\n");
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: integer\n        name: value\n"));
                if item_min(item).is_some() || item_max(item).is_some() {
                    out.push_str("        range:\n");
                    if let Some(min) = item_min(item) {
                        out.push_str(&format!("          min: {}\n", fmt_number(min / div(item))));
                    }
                    if let Some(max) = item_max(item) {
                        out.push_str(&format!("          max: {}\n", fmt_number(max / div(item))));
                    }
                }
                if scale(item) != 0 {
                    out.push_str("        mapping:\n");
                    out.push_str(&format!("          - scale: {}\n", fmt_number(div(item))));
                }
            }
            "integer" | "value" => {
                out.push_str("  - entity: sensor\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: integer\n        name: sensor\n"));
                if let Some(unit) = item_unit(item) {
                    out.push_str(&format!("        unit: {}\n", yaml_str(&unit)));
                }
                if scale(item) != 0 {
                    out.push_str("        mapping:\n");
                    out.push_str(&format!("          - scale: {}\n", fmt_number(div(item))));
                }
            }
            "enum" if item.is_writable() => {
                out.push_str("  - entity: select\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    category: config\n");
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: string\n        name: option\n"));
                let values = item_enum_values(item);
                if !values.is_empty() {
                    out.push_str("        mapping:\n");
                    for v in &values {
                        out.push_str(&format!("          - dps_val: {}\n            value: {}\n", yaml_str(v), yaml_str(v)));
                    }
                }
            }
            "enum" => {
                out.push_str("  - entity: sensor\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: string\n        name: sensor\n"));
                let values = item_enum_values(item);
                if !values.is_empty() {
                    out.push_str("        mapping:\n");
                    for v in &values {
                        out.push_str(&format!("          - dps_val: {}\n            value: {}\n", yaml_str(v), yaml_str(v)));
                    }
                }
            }
            "string" if item.is_writable() => {
                out.push_str("  - entity: text\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: string\n        name: value\n"));
            }
            "json" => {
                out.push_str("  - entity: sensor\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: string\n        name: sensor\n"));
            }
            _ => {
                out.push_str("  - entity: sensor\n");
                out.push_str(&format!("    name: {}\n", yaml_str(&desc)));
                out.push_str("    dps:\n");
                out.push_str(&format!("      - id: {dp}\n        type: string\n        name: sensor\n"));
            }
        }
    }
    out
}

#[cfg(test)]
mod generator_tests {
    use super::*;

    fn sample_device() -> DeviceRecord {
        let schema: Vec<SchemaItem> = serde_json::from_value(json!([
            {"dp": "1", "dp_id": 1, "code": "water_use_data", "codes": ["water_use_data"], "type": "Integer", "values": {"min": 0, "max": 100000, "scale": 2, "step": 1, "unit": "L"}, "in_status": true, "in_functions": false},
            {"dp": "4", "dp_id": 4, "code": "report_period_set", "codes": ["report_period_set"], "type": "Integer", "values": {"min": 1, "max": 1440, "scale": 0, "step": 1}, "in_status": true, "in_functions": true},
            {"dp": "2", "dp_id": 2, "code": "mode", "codes": ["mode"], "type": "Enum", "values": {"range": ["white", "colour", "scene"]}, "in_status": true, "in_functions": true},
            {"dp": "3", "dp_id": 3, "code": "switch_led", "codes": ["switch_led"], "type": "Boolean", "values": {}, "in_status": true, "in_functions": true},
            {"dp": "5", "dp_id": 5, "code": "fault", "codes": ["fault"], "type": "Boolean", "values": {}, "in_status": true, "in_functions": false}
        ])).unwrap();
        DeviceRecord {
            id: "zigbee-water-1".into(),
            name: "Zigbee Ultrasonic Water Meter".into(),
            product_id: "ajlu4cud".into(),
            product_name: "Ultrasonic Water Meter".into(),
            model: "TS0601".into(),
            sub: true,
            node_id: "a4c1383c18fd6d77".into(),
            gateway_id: "gw-1".into(),
            schema,
            ..Default::default()
        }
    }

    #[test]
    fn hidden_dps_are_detected_against_schema() {
        let dev = sample_device();
        let mut dps = std::collections::HashMap::new();
        dps.insert("1".to_string(), json!(1250));
        dps.insert("4".to_string(), json!(60));
        dps.insert("9".to_string(), json!(42));
        dps.insert("101".to_string(), json!("secret"));
        let hidden = hidden_dps(&dev, &dps);
        let keys: Vec<String> = hidden.iter().map(|(k, _)| k.clone()).collect();
        assert_eq!(keys, vec!["9".to_string(), "101".to_string()]);
        assert!(is_hidden_dp(&dev, "9"));
        assert!(!is_hidden_dp(&dev, "4"));
        assert!(!is_hidden_dp(&dev, "mode"));
    }

    #[test]
    fn z2m_converter_contains_types_converters_and_exposes() {
        let dev = sample_device();
        let js = zigbee2mqtt_converter(&dev, Lang::Ru);
        assert!(js.contains("export default definition;"));
        assert!(js.contains("tuya.modernExtend.tuyaBase({dp: true})"));
        assert!(js.contains("e.numeric(\"water_use_data\", ea.STATE).withValueMin(0).withValueMax(1000)"));
        assert!(js.contains("withUnit(\"L\")"));
        assert!(js.contains("[1, \"water_use_data\", tuya.valueConverter.divideBy100]"));
        assert!(js.contains("[4, \"report_period_set\", tuya.valueConverter.raw]"));
        assert!(js.contains("e.binary(\"switch_led\", ea.STATE_SET, true, false)"));
        assert!(js.contains("[3, \"switch_led\", tuya.valueConverter.trueFalse1]"));
        assert!(js.contains("e.binary(\"fault\", ea.STATE, true, false)"));
        assert!(js.contains("e.enum(\"mode\", ea.STATE_SET, [\"white\", \"colour\", \"scene\"])"));
        assert!(js.contains("\"white\": tuya.enum(0), \"colour\": tuya.enum(1), \"scene\": tuya.enum(2)"));
        assert!(js.contains("fingerprint"));
        assert!(js.contains("_TZE200_REPLACE_ME"));
    }

    #[test]
    fn tuya_local_yaml_maps_entities() {
        let dev = sample_device();
        let yaml = tuya_local_yaml(&dev, Lang::Ru);
        assert!(yaml.contains("name: \"Zigbee Ultrasonic Water Meter\""));
        assert!(yaml.contains("products:"));
        assert!(yaml.contains("id: \"ajlu4cud\""));
        assert!(yaml.contains("- entity: sensor"));
        assert!(yaml.contains("id: 1"));
        assert!(yaml.contains("scale: 100"));
        assert!(yaml.contains("- entity: number"));
        assert!(yaml.contains("min: 1"));
        assert!(yaml.contains("max: 1440"));
        assert!(yaml.contains("- entity: select"));
        assert!(yaml.contains("name: option"));
        assert!(yaml.contains("dps_val: \"colour\""));
        assert!(yaml.contains("- entity: switch"));
        assert!(yaml.contains("- entity: binary_sensor"));
        assert!(yaml.contains("a4c1383c18fd6d77"));
    }

    #[test]
    fn localtuya_yaml_maps_platforms() {
        let dev = sample_device();
        let yaml = localtuya_yaml(&dev, "192.168.1.50", "0123456789abcdef", "3.3", Lang::Ru);
        assert!(yaml.contains("localtuya:"));
        assert!(yaml.contains("host: \"192.168.1.50\""));
        assert!(yaml.contains("device_id: \"zigbee-water-1\""));
        assert!(yaml.contains("protocol_version: \"3.3\""));
        assert!(yaml.contains("- platform: switch"));
        assert!(yaml.contains("- platform: number"));
        assert!(yaml.contains("stepsize_value: 1"));
        assert!(yaml.contains("- platform: select"));
        assert!(yaml.contains("options: \"white;colour;scene\""));
        assert!(yaml.contains("- platform: sensor"));
        assert!(yaml.contains("scaling: 0.01"));
        assert!(yaml.contains("unit_of_measurement: \"L\""));
        assert!(yaml.contains("- platform: binary_sensor"));
    }
}

