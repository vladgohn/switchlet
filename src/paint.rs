//! Turns looks into an image. Icons and labels are drawn once per display scale and kept.

use crate::draw::{self, Mask};
use crate::layout::{px, Grid};
use crate::panel::Look;
use crate::text::Font;
use crate::theme;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tiny_skia::Pixmap;

macro_rules! embedded {
    ($($name:literal),* $(,)?) => {
        fn builtin(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg"))),)*
                _ => None,
            }
        }
    };
}
embedded!(
    "laptop", "power", "apple", "power-sleep", "nas", "crown", "television",
    "timer-sand", "timer-sand-complete", "timer-sand-paused",
    "microsoft-xbox", "microsoft-xbox-controller", "microsoft-xbox-controller-off",
    "server", "desktop-tower-monitor", "raspberry-pi", "router-wireless", "lightbulb", "linux",
    "microsoft-windows", "printer", "speaker", "cctv", "power-plug",
);

pub fn has_icon(name: &str, folder: &Path) -> bool {
    load_icon(name, folder, 24).is_some()
}

/// A file in the icons folder wins over the built-in icon.
fn load_icon(name: &str, folder: &Path, size: i32) -> Option<Mask> {
    if let Ok(svg) = std::fs::read(folder.join(format!("{name}.svg"))) {
        return draw::icon(&svg, size);
    }
    let name = match name {
        "xbox-console" => "microsoft-xbox",
        "xbox-pad" => "microsoft-xbox-controller",
        "xbox-pad-off" => "microsoft-xbox-controller-off",
        other => other,
    };
    draw::icon(builtin(name)?, size)
}

pub struct Painter {
    font: Font,
    folder: PathBuf,
    scale: f32,
    icons: HashMap<String, Option<Mask>>,
    labels: HashMap<String, Option<Mask>>,
}

impl Painter {
    pub fn new(font: Font, folder: PathBuf) -> Self {
        Self { font, folder, scale: 0.0, icons: HashMap::new(), labels: HashMap::new() }
    }

    pub fn paint(&mut self, looks: &[Look], grid: &Grid, scale: f32) -> Option<Pixmap> {
        if self.scale != scale {
            self.scale = scale;
            self.icons.clear();
            self.labels.clear();
        }
        let (w, h) = grid.size();
        let mut canvas = Pixmap::new(w as u32, h as u32)?;
        let box_size = px(theme::ICON_BOX, scale);
        let shadow = px(theme::SHADOW_OFFSET, scale);
        let size = theme::FONT_SIZE * scale;

        for look in looks {
            let cell = grid.cell(look.at.0, look.at.1, look.span);
            draw::rounded(&mut canvas, cell, theme::RADIUS * scale, look.fill);

            if let Some(name) = &look.icon {
                let folder = &self.folder;
                let mask = self.icons.entry(name.clone()).or_insert_with(|| load_icon(name, folder, box_size));
                if let Some(mask) = mask {
                    let x = if look.label.is_some() {
                        cell.x + px(theme::ICON_LEFT, scale)
                    } else {
                        // Alone in a button, a lopsided shape such as the moon is centred by what is visible.
                        cell.x + (cell.w - box_size) / 2 - mask.off_centre()
                    };
                    let y = cell.y + (cell.h - box_size) / 2;
                    draw::tinted(&mut canvas, mask, x + shadow, y + shadow, theme::SHADOW);
                    draw::tinted(&mut canvas, mask, x, y, look.icon_ink);
                }
            }

            if let Some(label) = &look.label {
                let font = &self.font;
                let mask = self.labels.entry(label.clone()).or_insert_with(|| font.mask(label, size).ok());
                if let Some(mask) = mask {
                    let x = if look.icon.is_some() {
                        cell.x + px(theme::LABEL_LEFT, scale)
                    } else {
                        cell.x + (cell.w - mask.w) / 2 - mask.x
                    };
                    // Centre the capital letters, not the line of text.
                    let middle = cell.y as f32 + cell.h as f32 / 2.0;
                    let baseline = (middle + font.capital_height(size) / 2.0).round() as i32;
                    draw::tinted(&mut canvas, mask, x + shadow, baseline + shadow, theme::SHADOW);
                    draw::tinted(&mut canvas, mask, x, baseline, look.label_ink);
                }
            }
        }
        Some(canvas)
    }
}
