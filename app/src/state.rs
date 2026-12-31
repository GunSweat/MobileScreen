use crate::protocol::Mode;
use eframe::egui::{ColorImage, Context};
use std::net::TcpStream;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// A phone waiting for the user to press Accept or Deny.
pub struct Request {
    pub name: String,
    pub mode: Mode,
    pub answer: Sender<bool>,
}

pub struct Session {
    pub id: u64,
    pub name: String,
    pub mode: Mode,
    pub link: TcpStream,
}

#[derive(Default)]
pub struct State {
    pub request: Option<Request>,
    pub session: Option<Session>,
    /// Newest phone picture, until the window takes it.
    pub picture: Option<ColorImage>,
    pub error: Option<String>,
    /// Set once the window exists, to redraw it when something happens.
    pub window: Option<Context>,
}

impl State {
    pub fn redraw(&self) {
        if let Some(window) = &self.window {
            window.request_repaint();
        }
    }
}

pub type Shared = Arc<Mutex<State>>;
