//! Saves the phone's picture into the Pictures folder.

use eframe::egui::ColorImage;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn save(picture: &ColorImage) -> Result<PathBuf, String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .ok_or("no home folder")?;
    let folder = home.join("Pictures");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let path = folder.join(format!("MobileScreen-{time}.png"));
    let [width, height] = picture.resolution();
    let pixels = picture
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    image::RgbImage::from_raw(width as u32, height as u32, pixels)
        .ok_or("bad picture")?
        .save(&path)
        .map_err(|e| e.to_string())?;
    Ok(path)
}
