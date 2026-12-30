//! CPU drawing: rounded rectangles and tinted alpha masks on a premultiplied RGBA canvas.

use crate::layout::Rect;
use crate::theme::Rgba;
use resvg::usvg;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

/// An alpha image with an offset from its anchor point.
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
}

impl Mask {
    /// How far the visible shape sits from the middle of its box, horizontally.
    pub fn off_centre(&self) -> i32 {
        let visible = |x: &i32| (0..self.h).any(|y| self.data[(y * self.w + x) as usize] > 60);
        match ((0..self.w).find(visible), (0..self.w).rev().find(visible)) {
            (Some(first), Some(last)) => (first + last + 1 - self.w).div_euclid(2),
            _ => 0,
        }
    }
}

/// Renders an SVG into a square box and keeps only its shape. Its own colours are ignored,
/// linked files are never loaded.
pub fn icon(svg: &[u8], size: i32) -> Option<Mask> {
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default(), &resolvers).ok()?;
    let mut pixmap = Pixmap::new(size as u32, size as u32)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let k = size as f32 / w.max(h);
    let centred = Transform::from_scale(k, k)
        .post_translate((size as f32 - w * k) / 2.0, (size as f32 - h * k) / 2.0);
    resvg::render(&tree, centred, &mut pixmap.as_mut());
    let data = pixmap.data().iter().skip(3).step_by(4).copied().collect();
    Some(Mask { x: 0, y: 0, w: size, h: size, data })
}

pub fn rounded(canvas: &mut Pixmap, r: Rect, radius: f32, color: Rgba) {
    let (l, t) = (r.x as f32, r.y as f32);
    let (right, b) = (l + r.w as f32, t + r.h as f32);
    let k = radius * 0.447_715; // distance of the control points from the corner
    let mut p = PathBuilder::new();
    p.move_to(l + radius, t);
    p.line_to(right - radius, t);
    p.cubic_to(right - k, t, right, t + k, right, t + radius);
    p.line_to(right, b - radius);
    p.cubic_to(right, b - k, right - k, b, right - radius, b);
    p.line_to(l + radius, b);
    p.cubic_to(l + k, b, l, b - k, l, b - radius);
    p.line_to(l, t + radius);
    p.cubic_to(l, t + k, l + k, t, l + radius, t);
    p.close();
    if let Some(path) = p.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(color.0, color.1, color.2, color.3));
        paint.anti_alias = true;
        canvas.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn tinted(canvas: &mut Pixmap, mask: &Mask, x: i32, y: i32, color: Rgba) {
    let (cw, ch) = (canvas.width() as i32, canvas.height() as i32);
    let out = canvas.data_mut();
    for row in 0..mask.h {
        for col in 0..mask.w {
            let (px, py) = (x + mask.x + col, y + mask.y + row);
            if px < 0 || py < 0 || px >= cw || py >= ch {
                continue;
            }
            let a = mask.data[(row * mask.w + col) as usize] as u32 * color.3 as u32 / 255;
            if a == 0 {
                continue;
            }
            let i = ((py * cw + px) * 4) as usize;
            for (c, v) in [color.0, color.1, color.2, 255].into_iter().enumerate() {
                let under = out[i + c] as u32;
                out[i + c] = ((v as u32 * a + under * (255 - a) + 127) / 255) as u8;
            }
        }
    }
}
