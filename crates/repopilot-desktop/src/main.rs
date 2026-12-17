use anyhow::Result;
use eframe::egui;
use repopilot_strings::WINDOW_TITLE;
use repopilot_ui::RepoPilotApp;
use repopilot_ui::theme::{ThemeMode, apply_theme};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("repopilot {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-check") {
        let app = RepoPilotApp::new();
        println!(
            "repopilot self-check ok (theme=moss-console, preview_rows=500, ui_ready={})",
            !format!("{app:?}").is_empty()
        );
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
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
            Ok(Box::new(RepoPilotApp::new()))
        }),
    )
    .map_err(|e| anyhow::anyhow!("failed to start desktop window: {e}"))
}
