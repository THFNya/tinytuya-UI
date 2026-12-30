//! Application module: state, background operations and UI views.

pub mod ops;
pub mod state;

pub use state::App;

use crate::widgets::ToastKind;
use std::time::Duration;

impl eframe::App for App {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.process_ui_events(ctx);

        // Clipboard feedback from inline copy buttons.
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(eframe::egui::Id::new("tt_copy_pulse")))
            .unwrap_or(false)
        {
            let msg = self.tr("Скопировано в буфер обмена", "Copied to clipboard");
            self.toast(msg, ToastKind::Info);
        }

        self.periodic_tasks(ctx);

        let runtime_problem = self.runtime_error.is_some() || (!self.bridge_ready && self.bridge_error.is_some());
        if runtime_problem {
            self.view_bridge_problem(ctx);
            self.render_toasts(ctx);
        } else if !self.bridge_ready {
            self.render_loading(ctx);
        } else if self.need_onboarding() {
            self.view_onboarding(ctx);
            self.render_toasts(ctx);
        } else {
            self.render_main(ctx);
            if self.settings_open {
                self.view_settings(ctx);
            }
            self.render_toasts(ctx);
        }

        // Keep the UI responsive for spinners/toasts without busy-looping.
        if self.has_active_tasks() {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(300));
        } else {
            ctx.request_repaint_after(Duration::from_secs(20));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_cache_now();
        self.save_settings_now();
        if let Some(b) = &self.bridge {
            b.shutdown();
        }
    }
}
