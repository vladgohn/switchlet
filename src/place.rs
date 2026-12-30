//! Where the panel stands. Kept as a distance from the bottom left of the primary work area in logical pixels,
//! so it survives a change of scale, resolution or taskbar height.

use std::path::Path;

/// Logical pixels within which an edge pulls the panel to itself.
const SNAP: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Place {
    pub right: f32,
    pub up: f32,
}

impl Place {
    pub fn from_pixels(x: i32, y: i32, height: i32, primary: Area, scale: f32) -> Self {
        Self { right: (x - primary.left) as f32 / scale, up: (primary.bottom - height - y) as f32 / scale }
    }

    pub fn to_pixels(self, height: i32, primary: Area, scale: f32) -> (i32, i32) {
        (
            primary.left + (self.right * scale).round() as i32,
            primary.bottom - height - (self.up * scale).round() as i32,
        )
    }

    pub fn load(file: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        let mut numbers = text.split_whitespace().map(|n| n.parse::<f32>().ok().filter(|n| n.is_finite()));
        Some(Self { right: numbers.next()??, up: numbers.next()?? })
    }

    pub fn save(self, file: &Path) {
        let _ = std::fs::write(file, format!("{} {}\n", self.right, self.up));
    }
}

/// Keeps the panel inside a work area. With `snap`, also pulls it to an edge that is close.
pub fn fit(x: i32, y: i32, w: i32, h: i32, area: Area, scale: f32, snap: bool) -> (i32, i32) {
    let axis = |at: i32, low: i32, high: i32| {
        let near = if snap { (SNAP * scale) as i32 } else { 0 };
        if at < low + near {
            low
        } else if at > high - near {
            high.max(low)
        } else {
            at
        }
    };
    (axis(x, area.left, area.right - w), axis(y, area.top, area.bottom - h))
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: Area = Area { left: 0, top: 0, right: 2880, bottom: 1728 };

    #[test]
    fn stays_on_screen_and_snaps() {
        assert_eq!(fit(-50, 5000, 333, 109, AREA, 1.5, false), (0, 1619));
        assert_eq!(fit(9, 1610, 333, 109, AREA, 1.5, true), (0, 1619));
        assert_eq!(fit(400, 800, 333, 109, AREA, 1.5, true), (400, 800));
    }

    #[test]
    fn position_survives_a_change_of_scale() {
        let place = Place::from_pixels(300, 1319, 109, AREA, 1.5);
        assert_eq!(place, Place { right: 200.0, up: 200.0 });
        assert_eq!(place.to_pixels(109, AREA, 1.5), (300, 1319));
        assert_eq!(place.to_pixels(144, AREA, 2.0), (400, 1184));
    }
}
