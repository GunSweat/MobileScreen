//! How sharp and how smooth the picture is, in either direction.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The longer side of a sent picture is at most this.
    pub side: u32,
    /// JPEG quality.
    pub quality: u8,
    pub fps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            side: 1600,
            quality: 70,
            fps: 30,
        }
    }
}

impl Settings {
    /// Applies a `side`, `quality` or `fps` message, keeping values sensible.
    /// Returns false for anything else.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let Ok(value) = value.parse::<u32>() else {
            return false;
        };
        match key {
            "side" => self.side = value.clamp(480, 2560),
            "quality" => self.quality = value.clamp(20, 95) as u8,
            "fps" => self.fps = value.clamp(5, 60),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_from_the_phone_stay_in_range() {
        let mut s = Settings::default();
        assert!(s.set("side", "99999") && s.set("quality", "1") && s.set("fps", "0"));
        assert_eq!((s.side, s.quality, s.fps), (2560, 20, 5));
        assert!(!s.set("fps", "fast"));
        assert!(!s.set("volume", "3"));
    }
}
