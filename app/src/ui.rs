use crate::app::Shared;
use crate::session::{SHARE_PHONE, VIEW_PC};
use crate::shot;
use eframe::egui::{self, ColorImage};
use pmb::host::{Host, SessionInfo};
use pmb::prefs::Prefs;
use pmb::ui;
use std::sync::atomic::Ordering;
use std::time::Duration;

const SIDES: [(u32, &str); 4] = [
    (960, "Fast (960 px)"),
    (1280, "Balanced (1280 px)"),
    (1600, "Sharp (1600 px)"),
    (2560, "Full (2560 px)"),
];

pub struct Window {
    host: Host,
    app: Shared,
    prefs: Prefs,
    address: Option<String>,
    on_top: bool,
    /// Quarter turns of the phone picture.
    turns: u8,
    /// The number and rotation of the picture in `texture`.
    uploaded: (u64, u8),
    texture: Option<egui::TextureHandle>,
    fullscreen: bool,
    saved: Option<String>,
}

fn rotate(picture: &ColorImage, turns: u8) -> ColorImage {
    let [w, h] = picture.resolution();
    let [new_w, new_h] = if turns % 2 == 1 { [h, w] } else { [w, h] };
    let pixels = picture.pixels();
    let mut out = Vec::with_capacity(pixels.len());
    for y in 0..new_h {
        for x in 0..new_w {
            let (from_x, from_y) = match turns % 4 {
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                3 => (w - 1 - y, x),
                _ => (x, y),
            };
            out.push(pixels[from_y * w + from_x]);
        }
    }
    ColorImage::new([new_w, new_h], out)
}

impl Window {
    pub fn new(ctx: &egui::Context, host: Host, app: Shared, prefs: Prefs) -> Self {
        ui::apply(ctx);
        let window = Self {
            address: pmb::discovery::local_address(),
            on_top: prefs.get("on_top", false),
            host,
            app,
            prefs,
            turns: 0,
            uploaded: (0, 0),
            texture: None,
            fullscreen: false,
            saved: None,
        };
        window.apply_on_top(ctx);
        window
    }

    fn apply_on_top(&self, ctx: &egui::Context) {
        let level = if self.on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }

    fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        if self.fullscreen != on {
            self.fullscreen = on;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
        }
    }

    /// Uploads the newest phone picture, if it changed.
    fn update_texture(&mut self, ctx: &egui::Context) {
        let number = self.app.pictures.load(Ordering::Relaxed);
        if self.texture.is_some() && self.uploaded == (number, self.turns) {
            return;
        }
        let Some(picture) = self.app.picture.lock().unwrap().clone() else {
            return;
        };
        let picture = rotate(&picture, self.turns);
        self.uploaded = (number, self.turns);
        match &mut self.texture {
            Some(texture) => texture.set(picture, egui::TextureOptions::LINEAR),
            None => {
                // Make the window the shape of the phone once.
                let [width, height] = picture.resolution();
                let scale = 760.0 / width.max(height) as f32;
                let size = egui::vec2(width as f32 * scale, height as f32 * scale + 90.0);
                let size = egui::vec2(size.x.max(480.0), size.y);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                self.texture =
                    Some(ctx.load_texture("phone", picture, egui::TextureOptions::LINEAR));
            }
        }
    }

    /// The toolbar and picture while the PC shows the phone.
    fn phone_screen(&mut self, ui: &mut egui::Ui) {
        let bar = egui::Panel::top("bar").frame(egui::Frame::new().inner_margin(8));
        if !self.fullscreen {
            bar.show(ui, |ui| {
                let host = self.host.clone();
                let status = host.status();
                let Some(session) = &status.session else {
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    let paused = self.app.paused_here.load(Ordering::Relaxed);
                    if ui::primary(ui, if paused { "Resume" } else { "Pause" }) {
                        self.app.paused_here.store(!paused, Ordering::Relaxed);
                        session.control("pause", u8::from(!paused));
                    }
                    if ui.button("Rotate").clicked() {
                        self.turns = (self.turns + 1) % 4;
                    }
                    if ui.button("Save picture").clicked() {
                        let picture = self.app.picture.lock().unwrap().clone();
                        if let Some(picture) = picture {
                            self.saved = Some(match shot::save(&rotate(&picture, self.turns)) {
                                Ok(path) => format!("Saved {}", path.display()),
                                Err(e) => format!("Could not save: {e}"),
                            });
                        }
                    }
                    if ui.button("Full screen").clicked() {
                        self.set_fullscreen(ui.ctx(), true);
                    }
                    if ui::danger(ui, "Disconnect") {
                        session.disconnect();
                    }
                });
                self.quality(ui, session);
                let note = if self.app.paused_by_phone.load(Ordering::Relaxed) {
                    Some("Paused on the phone".to_string())
                } else {
                    self.saved.clone()
                };
                if let Some(note) = note {
                    ui::hint(ui, note);
                }
            });
        }
        let frame = egui::Frame::new().fill(egui::Color32::BLACK);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if let Some(texture) = self.texture.clone() {
                ui.centered_and_justified(|ui| {
                    let image = egui::Image::new(&texture).shrink_to_fit();
                    let response = ui.add(image.sense(egui::Sense::click()));
                    if response.double_clicked() {
                        let on = !self.fullscreen;
                        self.set_fullscreen(ui.ctx(), on);
                    }
                });
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.set_fullscreen(ui.ctx(), false);
        }
        if ui.input(|i| i.key_pressed(egui::Key::F11)) {
            let on = !self.fullscreen;
            self.set_fullscreen(ui.ctx(), on);
        }
    }

    /// Resolution, quality and frame rate, sent to the phone when it is the
    /// one capturing.
    fn quality(&mut self, ui: &mut egui::Ui, session: &SessionInfo) {
        if self.quality_controls(ui) && session.mode == SHARE_PHONE {
            let s = *self.app.settings.lock().unwrap();
            session.control("side", s.side);
            session.control("quality", s.quality);
            session.control("fps", s.fps);
        }
    }

    /// Returns true when a setting changed.
    fn quality_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let before = *self.app.settings.lock().unwrap();
        let mut s = before;
        let mut dragging = false;
        ui.horizontal_wrapped(|ui| {
            let name = SIDES
                .iter()
                .find(|(side, _)| *side == s.side)
                .map_or_else(|| format!("{} px", s.side), |(_, n)| n.to_string());
            egui::ComboBox::from_id_salt("side")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (side, name) in SIDES {
                        ui.selectable_value(&mut s.side, side, name);
                    }
                });
            egui::ComboBox::from_id_salt("fps")
                .selected_text(format!("{} fps", s.fps))
                .show_ui(ui, |ui| {
                    for fps in [15, 30, 60] {
                        ui.selectable_value(&mut s.fps, fps, format!("{fps} fps"));
                    }
                });
        });
        let slider = ui.add(egui::Slider::new(&mut s.quality, 20..=95).text("Quality"));
        dragging |= slider.dragged();
        if s == before {
            // A finished drag still has to be applied.
            return slider.drag_stopped() && self.save_quality(before);
        }
        *self.app.settings.lock().unwrap() = s;
        !dragging && self.save_quality(s)
    }

    fn save_quality(&mut self, s: crate::settings::Settings) -> bool {
        self.prefs.set("side", s.side);
        self.prefs.set("quality", s.quality);
        self.prefs.set("fps", s.fps);
        self.app.apply_settings(&self.host);
        true
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        ui::page(ui, |ui| {
            let host = self.host.clone();
            let status = host.status();
            let paused = self.app.paused();
            let (state, color) = match (&status.request, &status.session) {
                (Some(_), _) => ("Phone is asking", ui::WARN),
                (_, Some(_)) if paused => ("Paused", ui::WARN),
                (_, Some(s)) if s.mode == VIEW_PC => ("Sharing your screen", ui::BAD),
                (_, Some(_)) => ("Connected", ui::GOOD),
                _ => ("Waiting", ui::ACCENT),
            };
            ui::header(ui, "MobileScreen", state, color);

            if let Some(request) = &status.request {
                let wish = if request.mode == VIEW_PC {
                    "wants to see your PC screen"
                } else {
                    "wants to show its screen here"
                };
                ui::card(ui, |ui| {
                    ui::title(ui, &format!("{} {wish}", request.name));
                    ui::code(ui, &request.code);
                    ui.horizontal(|ui| {
                        if ui::primary(ui, "Accept") {
                            request.answer(true);
                        }
                        if ui.button("Deny").clicked() {
                            request.answer(false);
                        }
                    });
                });
            }

            if status.session.is_some() || status.request.is_none() {
                ui::card(ui, |ui| match &status.session {
                    Some(session) => {
                        let viewing = session.mode == VIEW_PC;
                        ui::title(
                            ui,
                            &if viewing {
                                format!("{} is viewing your screen", session.name)
                            } else {
                                format!("Waiting for {}'s screen", session.name)
                            },
                        );
                        ui::hint(ui, ui::duration(session.since.elapsed().as_secs()));
                        if self.app.paused_by_phone.load(Ordering::Relaxed) {
                            ui::hint(ui, "Paused on the phone");
                        }
                        ui.horizontal(|ui| {
                            let here = self.app.paused_here.load(Ordering::Relaxed);
                            if viewing && ui::primary(ui, if here { "Resume" } else { "Pause" }) {
                                self.app.paused_here.store(!here, Ordering::Relaxed);
                                self.app.apply_pause();
                                session.control("hostpause", u8::from(!here));
                            }
                            if ui::danger(ui, "Disconnect") {
                                session.disconnect();
                            }
                        });
                    }
                    None => {
                        ui::title(ui, "Waiting for your phone");
                        ui::hint(ui, "Open MobileScreen on it. It finds this PC by itself.");
                        if let Some(address) = &self.address {
                            ui::hint(ui, format!("This PC is {address}"));
                        }
                    }
                });
            }

            if let Some(error) = &status.error {
                ui::error(ui, error);
            }

            ui::card(ui, |ui| {
                ui::title(ui, "Picture");
                match &status.session {
                    Some(session) => self.quality(ui, session),
                    None => {
                        self.quality_controls(ui);
                    }
                }
                if ui
                    .checkbox(&mut self.on_top, "Keep this window on top")
                    .changed()
                {
                    self.prefs.set("on_top", self.on_top);
                    self.apply_on_top(ui.ctx());
                }
            });

            if status.session.is_none() && status.request.is_none() {
                ui::phones(ui, &self.host);
            }
        });
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let sharing = self
            .host
            .status()
            .session
            .as_ref()
            .is_some_and(|s| s.mode == SHARE_PHONE);
        if sharing {
            self.update_texture(ui.ctx());
        } else {
            self.texture = None;
            self.saved = None;
            self.set_fullscreen(ui.ctx(), false);
        }
        // A waiting request is shown on the home page, also during a session.
        if self.texture.is_some() && self.host.status().request.is_none() {
            self.phone_screen(ui);
        } else {
            self.home(ui);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        ui::screenshot_hook(ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    #[test]
    fn rotating_turns_clockwise() {
        let [a, b] = [Color32::RED, Color32::BLUE];
        let row = ColorImage::new([2, 1], vec![a, b]);
        let turned = rotate(&row, 1);
        assert_eq!(
            (turned.resolution(), turned.pixels()),
            ([1, 2], &[a, b][..])
        );
        assert_eq!(rotate(&row, 2).pixels(), &[b, a]);
        assert_eq!(rotate(&row, 3).pixels(), &[b, a]);
    }
}
