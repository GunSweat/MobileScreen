// No console window next to the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod capture;
mod session;
mod settings;
mod shot;
mod ui;

use eframe::egui;
use pmb::host::{Config, Host};
use pmb::prefs::Prefs;
use std::sync::{Arc, OnceLock};

const CONFIG: Config = Config {
    app: "screen",
    service: "MobileScreen",
    port: 47600,
    bluetooth: None,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let prefs = Prefs::load("mobilescreen");
    let shared = app::Shared::default();
    {
        let mut settings = shared.settings.lock().unwrap();
        for key in ["side", "quality", "fps"] {
            settings.set(key, &prefs.get(key, String::new()));
        }
    }
    // The session handler needs the host it belongs to.
    let handle = Arc::new(OnceLock::new());
    let (app, host_in_session) = (shared.clone(), handle.clone());
    let host = Host::start(CONFIG, move |s| session::run(s, &app, &host_in_session));
    let _ = handle.set(host.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([420.0, 440.0])
            .with_min_inner_size([360.0, 300.0])
            .with_app_id("mobilescreen"),
        ..Default::default()
    };
    eframe::run_native(
        "MobileScreen",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            host.on_change(move || ctx.request_repaint());
            Ok(Box::new(ui::Window::new(&cc.egui_ctx, host, shared, prefs)))
        }),
    )?;
    Ok(())
}
