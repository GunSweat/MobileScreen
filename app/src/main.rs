// No console window next to the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod capture;
mod protocol;
mod server;
mod state;
mod ui;

use eframe::egui;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let state = state::Shared::default();
    // A problem here (usually a second copy) is shown in the window.
    if let Err(e) = server::start(state.clone()) {
        let port = protocol::PORT;
        state.lock().unwrap().error = Some(format!(
            "Cannot listen on port {port}. Is MobileScreen already running? {e}"
        ));
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([420.0, 160.0])
            .with_app_id("mobilescreen"),
        ..Default::default()
    };
    eframe::run_native(
        "MobileScreen",
        options,
        Box::new(|cc| {
            state.lock().unwrap().window = Some(cc.egui_ctx.clone());
            Ok(Box::new(ui::Window {
                state,
                texture: None,
            }))
        }),
    )?;
    Ok(())
}
