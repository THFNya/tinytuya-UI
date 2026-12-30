//! Events delivered to the UI thread from background workers.

use crate::update::UpdateEvent;
use eframe::egui;
use serde_json::Value;
use std::sync::mpsc::Sender;

#[derive(Debug, Clone)]
pub enum UiEvent {
    /// A JSON message from the Python bridge (response or progress event).
    Bridge(Value),
    /// The bridge process with this generation has started.
    BridgeStarted(u64),
    /// The bridge process with this generation has exited.
    BridgeExited { generation: u64, reason: String },
    /// One line of bridge stderr (already written to bridge.log).
    BridgeStderr(String),
    /// Runtime/bridge setup error before the process could be started.
    BridgeLaunchError(String),
    /// Update subsystem events.
    Update(UpdateEvent),
}

/// A sender that also wakes up the egui UI, so background events are shown
/// immediately without polling the channel every frame.
#[derive(Clone)]
pub struct UiSender {
    tx: Sender<UiEvent>,
    ctx: egui::Context,
}

impl UiSender {
    pub fn new(tx: Sender<UiEvent>, ctx: egui::Context) -> Self {
        Self { tx, ctx }
    }
    pub fn send(&self, event: UiEvent) {
        let _ = self.tx.send(event);
        self.ctx.request_repaint();
    }
}
