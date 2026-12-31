use crate::protocol::Mode;
use crate::state::Shared;
use eframe::egui;
use std::net::{Shutdown, UdpSocket};

pub struct Window {
    pub state: Shared,
    pub texture: Option<egui::TextureHandle>,
}

/// The address this PC uses on the local network. Nothing is sent.
fn address() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket
        .connect("192.168.255.255:9")
        .or_else(|_| socket.connect("8.8.8.8:9"))
        .ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let mut state = self.state.lock().unwrap();
        if let Some(picture) = state.picture.take() {
            match &mut self.texture {
                Some(texture) => texture.set(picture, egui::TextureOptions::LINEAR),
                None => {
                    // Make the window the shape of the phone once.
                    let [width, height] = picture.resolution();
                    let scale = 800.0 / width.max(height) as f32;
                    let size = egui::vec2(width as f32, height as f32 + 40.0 / scale) * scale;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                    self.texture = Some(ui.ctx().load_texture(
                        "phone",
                        picture,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }
        if state
            .session
            .as_ref()
            .is_none_or(|s| s.mode != Mode::SharePhone)
        {
            self.texture = None;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(request) = &state.request {
                let wish = match request.mode {
                    Mode::ViewPc => "wants to see your PC screen",
                    Mode::SharePhone => "wants to show its screen here",
                };
                ui.heading(format!("{} {wish}", request.name));
                ui.horizontal(|ui| {
                    if ui.button("Accept").clicked() {
                        let _ = request.answer.send(true);
                    }
                    if ui.button("Deny").clicked() {
                        let _ = request.answer.send(false);
                    }
                });
                ui.separator();
            }
            if let Some(session) = &state.session {
                ui.horizontal(|ui| {
                    ui.label(match session.mode {
                        Mode::ViewPc => format!("{} is viewing your screen", session.name),
                        Mode::SharePhone => format!("Showing {}", session.name),
                    });
                    if ui.button("Disconnect").clicked() {
                        let _ = session.link.shutdown(Shutdown::Both);
                    }
                });
            } else if state.request.is_none() {
                ui.heading("MobileScreen");
                ui.label("Waiting for your phone. Open MobileScreen on it.");
                if let Some(address) = address() {
                    ui.small(format!("This PC: {address}"));
                }
            }
            if let Some(error) = &state.error {
                ui.colored_label(egui::Color32::RED, error);
            }
            if let Some(texture) = &self.texture {
                ui.centered_and_justified(|ui| {
                    ui.add(egui::Image::new(texture).shrink_to_fit());
                });
            }
        });
    }
}
