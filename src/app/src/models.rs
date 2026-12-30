//! Data model shared between the bridge JSON protocol, the cache file and the UI.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub fn default_timeout() -> f64 {
    2.5
}
pub fn default_retries() -> u32 {
    1
}
pub fn default_port() -> u16 {
    6668
}

/// Per-device local connection settings (stored separately from cloud data).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LocalSettings {
    /// IP/hostname override. Empty means "use discovered/cloud IP".
    pub address: String,
    /// Protocol version override ("3.1".."3.5"). Empty means "use cloud version".
    pub version: String,
    pub timeout: f64,
    pub retries: u32,
    pub port: u16,
    pub preserve_spaces: bool,
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            address: String::new(),
            version: String::new(),
            timeout: default_timeout(),
            retries: default_retries(),
            port: default_port(),
            preserve_spaces: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct SchemaItem {
    /// DP key used in local protocol payloads (usually the numeric DP id as a string).
    pub dp: String,
    pub dp_id: Option<i64>,
    /// Primary Tuya code (e.g. `switch_led`).
    pub code: String,
    #[serde(default)]
    pub codes: Vec<String>,
    #[serde(rename = "type")]
    pub type_name: Option<String>,
    #[serde(default)]
    pub values: Value,
    #[serde(default)]
    pub values_raw: Option<Value>,
    #[serde(default)]
    pub in_status: bool,
    #[serde(default)]
    pub in_functions: bool,
    #[serde(default)]
    pub raw: Vec<Value>,
}

impl SchemaItem {
    pub fn type_label(&self) -> &str {
        self.type_name.as_deref().unwrap_or("")
    }
    pub fn type_lower(&self) -> String {
        self.type_label().to_ascii_lowercase()
    }
    pub fn is_writable(&self) -> bool {
        self.in_functions
    }
    pub fn is_reportable(&self) -> bool {
        self.in_status
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct DeviceError {
    pub field: String,
    pub code: String,
    pub message: String,
    pub hint: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct DeviceRecord {
    pub id: String,
    pub name: String,
    pub local_key: String,
    pub mac: String,
    pub uuid: String,
    pub sn: String,
    pub category: String,
    pub product_name: String,
    pub product_id: String,
    pub biz_type: String,
    pub model: String,
    pub sub: bool,
    pub icon: String,
    pub version: String,
    pub last_ip: String,
    pub ip: String,
    pub node_id: String,
    pub gateway_id: String,
    pub uid: String,
    pub online_cloud: Option<bool>,
    pub cloud_status: Option<Value>,
    pub cloud_dps: HashMap<String, Value>,
    pub functions: Option<Value>,
    pub properties: Option<Value>,
    pub spec: Option<Value>,
    pub schema: Vec<SchemaItem>,
    pub raw_schema: Value,
    pub errors: Vec<DeviceError>,
    pub raw_device: Option<Value>,
    pub fetched_at: String,
}

impl DeviceRecord {
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            "(без названия)"
        } else {
            &self.name
        }
    }

    /// Child device that is reached through a parent gateway (Zigbee/BLE
    /// sub-device, virtual IR/RF device, etc.).  Such a device has no own
    /// Wi-Fi interface; commands are routed through the gateway by CID (node_id).
    pub fn via_gateway(&self) -> bool {
        self.sub || !self.node_id.trim().is_empty() || !self.gateway_id.trim().is_empty()
    }

    pub fn category_lower(&self) -> String {
        self.category.trim().to_ascii_lowercase()
    }

    /// Virtual device created by an IR/RF remote (air conditioner, TV, etc.).
    /// Tuya uses the `infrared_*` category family for these devices.
    pub fn is_ir_virtual_category(&self) -> bool {
        let c = self.category_lower();
        if c.is_empty() {
            return false;
        }
        c.starts_with("infrared") || matches!(c.as_str(), "ir_ac" | "ir_tv" | "ir_stb" | "ir_box" | "ir_dvd" | "ir_fan" | "ir_light" | "ir_heater" | "ir_water_heater" | "ir_air_purifier" | "ir_projector" | "ir_audio" | "ir_amplifier" | "ir_sweeper" | "ir_others")
    }

    /// Category of an IR/RF remote acting as a gateway (`wnykq` is the common
    /// Tuya category for IR/RF remotes; virtual devices listed under it are
    /// not Zigbee).
    pub fn is_ir_rf_gateway_category(&self) -> bool {
        let c = self.category_lower();
        if c.is_empty() {
            return false;
        }
        if matches!(
            c.as_str(),
            "wnykq" | "ir_remote" | "ir_gateway" | "ir_control" | "ir_rf" | "irrf" | "infrared_remote" | "infrared_gateway" | "rf" | "rf_remote" | "rf_gateway" | "rf433" | "rf_433" | "rf_gw"
        ) {
            return true;
        }
        c.contains("ir_remote")
            || c.contains("ir_gateway")
            || c.contains("ir_rf")
            || c.contains("infrared_remote")
            || c.contains("infrared_gateway")
            || c.contains("rf_remote")
            || c.contains("rf_gateway")
            || (c.starts_with("infrared") && (c.contains("remote") || c.contains("gateway") || c.contains("control")))
    }

    /// Category of a Zigbee gateway (used when the gateway has no children yet
    /// or when its children need to be classified without relying on the child
    /// category alone).
    pub fn is_zigbee_gateway_category(&self) -> bool {
        let c = self.category_lower();
        if c.is_empty() {
            return false;
        }
        matches!(c.as_str(), "wg" | "wg2" | "zg" | "zigbee" | "zigbee_gateway" | "zigbee_gw" | "zig_bridge" | "zigbee_bridge" | "gateway" | "hub" | "ty_gateway")
            || c.contains("zigbee")
            || c.contains("zig_bridge")
    }

    pub fn is_gateway_category(&self) -> bool {
        self.is_ir_rf_gateway_category() || self.is_zigbee_gateway_category()
    }

    /// Cloud value for a schema item, looked up by code (Tuya cloud status uses codes).
    pub fn cloud_value(&self, item: &SchemaItem) -> Option<&Value> {
        for code in std::iter::once(&item.code).chain(item.codes.iter()) {
            if let Some(v) = self.cloud_dps.get(code) {
                return Some(v);
            }
        }
        None
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct DiscoveredInfo {
    pub ip: String,
    pub version: String,
    pub at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct LocalSnapshot {
    pub ok: bool,
    pub at: String,
    pub address: String,
    pub version: Option<f64>,
    pub dev_type: String,
    pub dps: HashMap<String, Value>,
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// Cached cloud data plus local overrides. Stored in `<data_dir>/cache/devices.json`.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct CacheFile {
    pub version: u32,
    pub fetched_at: String,
    pub region: String,
    pub devices: Vec<DeviceRecord>,
    pub overrides: HashMap<String, LocalSettings>,
    pub discovered: HashMap<String, DiscoveredInfo>,
    pub local_snapshots: HashMap<String, LocalSnapshot>,
    pub raw_getdevices: Option<Value>,
    /// Time of the last LAN discovery pass (full scan or targeted find).
    #[serde(default)]
    pub lan_scan_at: String,
    /// Devices (non-sub) that were not found during the last LAN discovery: id -> scan time.
    #[serde(default)]
    pub lan_missing: HashMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Credentials {
    pub region: String,
    pub api_key: String,
    pub api_secret_enc: String,
    pub api_device_id: String,
}

impl Credentials {
    pub fn redacted(&self) -> Self {
        let mut c = self.clone();
        c.api_secret_enc.clear();
        c
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub language: String,
    pub theme: String,
    pub credentials: Option<Credentials>,
    pub auto_check_tinytuya: bool,
    pub auto_install_tinytuya: bool,
    pub auto_check_app: bool,
    pub selected_device: String,
    pub last_tinytuya_check: i64,
    pub hide_key: bool,
    pub window_w: f32,
    pub window_h: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 2,
            language: "ru".to_string(),
            theme: "dark".to_string(),
            credentials: None,
            auto_check_tinytuya: true,
            auto_install_tinytuya: true,
            auto_check_app: true,
            selected_device: String::new(),
            last_tinytuya_check: 0,
            hide_key: true,
            window_w: 1360.0,
            window_h: 860.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Bridge protocol structures
// ---------------------------------------------------------------------------

#[derive(Deserialize, Clone, Debug, Default)]
pub struct BridgeInfo {
    #[serde(default)]
    pub bridge_version: String,
    #[serde(default)]
    pub python_version: String,
    #[serde(default)]
    pub python_executable: String,
    #[serde(default)]
    pub tinytuya_version: String,
    #[serde(default)]
    pub tinytuya_file: String,
    #[serde(default)]
    pub tinytuya_overlay: bool,
    #[serde(default)]
    pub pylib: String,
    #[serde(default)]
    pub runtime_dir: String,
    #[serde(default)]
    pub import_error: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct BridgeErrorPayload {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub details: Option<Value>,
    #[serde(default)]
    pub traceback: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ExchangeFrame {
    #[serde(default)]
    pub t: String,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub frame_hex: String,
    #[serde(default)]
    pub length_bytes: u64,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub seqno: Option<u64>,
    #[serde(default)]
    pub cmd: Option<i64>,
    #[serde(default)]
    pub cmd_name: String,
    #[serde(default)]
    pub declared_length: Option<u64>,
    #[serde(default)]
    pub body_hex: String,
    #[serde(default)]
    pub retcode: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ExchangeNote {
    #[serde(default)]
    pub t: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Exchange {
    #[serde(default)]
    pub frames: Vec<ExchangeFrame>,
    #[serde(default)]
    pub notes: Vec<ExchangeNote>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LocalError {
    #[serde(rename = "type", default)]
    pub error_type: String,
    #[serde(default)]
    pub err: Option<String>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub payload: Option<Value>,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LocalEffective {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub version: Option<f64>,
    #[serde(default)]
    pub dev_type: String,
    #[serde(default)]
    pub requested_version: Option<Value>,
    #[serde(default)]
    pub cmd_retcode: Option<i64>,
    /// For Zigbee/sub-devices: id of the parent gateway that actually answered.
    #[serde(default)]
    pub via_gateway: Option<String>,
    /// For Zigbee/sub-devices: node_id (CID) used to address the child.
    #[serde(default)]
    pub cid: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LocalResult {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub response: Option<Value>,
    #[serde(default)]
    pub error: Option<LocalError>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub dps: HashMap<String, Value>,
    #[serde(default)]
    pub exchange: Exchange,
    #[serde(default)]
    pub effective: LocalEffective,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub finished_at: String,
    /// Protocol versions that were attempted (for read-only actions the bridge
    /// may retry other versions when the device reports Err 904/914).
    #[serde(default)]
    pub tried_versions: Vec<String>,
    /// True when a fallback protocol version succeeded instead of the requested one.
    #[serde(default)]
    pub version_switched: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct DiscoveredDevice {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub product_key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mac: String,
    #[serde(default)]
    pub has_key: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct DiscoverResult {
    #[serde(default)]
    pub devices: Vec<DiscoveredDevice>,
    #[serde(default)]
    pub raw: Value,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub scantime: f64,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct CloudSyncResult {
    #[serde(default)]
    pub devices: Vec<DeviceRecord>,
    #[serde(default)]
    pub raw: Value,
    #[serde(default)]
    pub fetched_at: String,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub duration_ms: u64,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct CloudRefreshResult {
    pub device: DeviceRecord,
    #[serde(default)]
    pub fetched_at: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct CloudLogsResult {
    #[serde(default)]
    pub response: Option<Value>,
    #[serde(default)]
    pub logs: Vec<Value>,
    #[serde(default)]
    pub days: u32,
    #[serde(default)]
    pub fetched_at: String,
}

/// A saved local exchange session (one local operation).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ExchangeSession {
    pub at: String,
    pub action: String,
    pub target: String,
    pub ok: bool,
    pub duration_ms: u64,
    pub effective_version: Option<f64>,
    pub effective_dev_type: String,
    pub error_summary: Option<String>,
    pub result: LocalResult,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct GithubRelease {
    #[serde(default)]
    pub tag_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub zipball_url: Option<String>,
    #[serde(default)]
    pub assets: Vec<GithubAsset>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct GithubAsset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}
