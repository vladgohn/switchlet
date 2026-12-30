//! Colours and sizes. The only place where they are defined: a button can use these names, never its own colour.

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

pub const SURFACE: Rgba = Rgba(28, 28, 28, 160);
pub const SURFACE_HOVER: Rgba = Rgba(48, 48, 48, 200);
pub const DANGER_HOVER: Rgba = Rgba(175, 45, 45, 230);
pub const OFF: Rgba = Rgba(151, 151, 151, 255);
pub const ON: Rgba = Rgba(0, 255, 64, 255);
pub const BUSY: Rgba = Rgba(230, 180, 60, 255);
pub const CAUTION: Rgba = Rgba(230, 180, 60, 230);
pub const ACCENT: Rgba = Rgba(90, 170, 255, 230);
pub const DANGER: Rgba = Rgba(220, 80, 80, 230);
pub const SHADOW: Rgba = Rgba(0, 0, 0, 255);

pub const FONT: &str = "Segoe UI";
/// 8 pt in logical pixels.
pub const FONT_SIZE: f32 = 32.0 / 3.0;

pub const GAP: f32 = 3.0;
pub const ROW_HEIGHT: f32 = 22.0;
pub const RADIUS: f32 = 5.0;
pub const ICON_BOX: f32 = 14.0;
/// Left edge of the icon box in a button with a label.
pub const ICON_LEFT: f32 = 10.0;
/// Left edge of the label in a button with an icon.
pub const LABEL_LEFT: f32 = 28.0;
pub const SHADOW_OFFSET: f32 = 1.0;
