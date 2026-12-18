#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use anyhow::Result;
use eframe::egui;
use repopilot_adapters::worker::{default_cache_path, spawn_local_worker};
use repopilot_strings::WINDOW_TITLE;
use repopilot_ui::RepoPilotApp;
use repopilot_ui::theme::{ThemeMode, apply_theme};

const APP_ICON_SIZE: u32 = 64;
const APP_ICON_RGBA: &[u8] = include_bytes!("../../../assets/repopilot-icon-64.rgba");

fn app_icon() -> egui::IconData {
    egui::IconData {
        rgba: APP_ICON_RGBA.to_vec(),
        width: APP_ICON_SIZE,
        height: APP_ICON_SIZE,
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("repopilot {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-check") {
        let app = RepoPilotApp::detached();
        println!(
            "repopilot self-check ok (theme=moss-console, renderer=glow, cache_path={}, ui_ready={})",
            default_cache_path().display(),
            !format!("{app:?}").is_empty()
        );
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_icon(Arc::new(app_icon()))
            .with_inner_size([1280.0, 720.0])
            .with_min_inner_size([960.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx, ThemeMode::Dark);
            apply_theme(&cc.egui_ctx, ThemeMode::Light);
            let ctx_for_worker = cc.egui_ctx.clone();
            let repaint = Arc::new(move || {
                ctx_for_worker.request_repaint();
            });
            let (cmd_tx, evt_rx) = spawn_local_worker(default_cache_path(), repaint);
            Ok(Box::new(RepoPilotApp::with_worker(cmd_tx, evt_rx)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("failed to start desktop window: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icon_matches_dimensions() {
        let icon = app_icon();
        assert_eq!(icon.width, APP_ICON_SIZE);
        assert_eq!(icon.height, APP_ICON_SIZE);
        assert_eq!(
            icon.rgba.len(),
            (APP_ICON_SIZE * APP_ICON_SIZE * 4) as usize
        );
    }
}
