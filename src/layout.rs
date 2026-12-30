//! The grid. Every track and the gap are scaled and rounded on their own, then added up,
//! so all gaps are equal in physical pixels at any display scale.

use crate::theme;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub struct Grid {
    columns: Vec<i32>,
    gap: i32,
    row: i32,
    rows: i32,
}

/// Rounds half up.
pub fn px(logical: f32, scale: f32) -> i32 {
    (logical * scale + 0.5).floor() as i32
}

impl Grid {
    pub fn new(columns: &[f32], rows: i32, scale: f32) -> Self {
        Self {
            columns: columns.iter().map(|c| px(*c, scale)).collect(),
            gap: px(theme::GAP, scale),
            row: px(theme::ROW_HEIGHT, scale),
            rows,
        }
    }

    /// `row` and `col` start at 1, as in the config.
    pub fn cell(&self, row: usize, col: usize, span: usize) -> Rect {
        let before: i32 = self.columns[..col - 1].iter().sum();
        let own: i32 = self.columns[col - 1..col - 1 + span].iter().sum();
        Rect {
            x: before + self.gap * (col as i32 - 1),
            y: (self.row + self.gap) * (row as i32 - 1),
            w: own + self.gap * (span as i32 - 1),
            h: self.row,
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (
            self.columns.iter().sum::<i32>() + self.gap * (self.columns.len() as i32 - 1),
            self.row * self.rows + self.gap * (self.rows - 1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const COLUMNS: [f32; 5] = [78.0, 34.0, 22.0, 37.5, 37.5];

    fn grid(scale: f32) -> Grid {
        Grid::new(&COLUMNS, 3, scale)
    }

    #[test]
    fn matches_the_spec_at_150_percent() {
        let g = grid(1.5);
        assert_eq!(g.size(), (333, 109));
        assert_eq!(g.cell(3, 4, 2).w, 117);
        assert_eq!(g.cell(3, 2, 2), Rect { x: 122, y: 76, w: 89, h: 33 });
    }

    #[test]
    fn all_gaps_are_equal_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
            let g = grid(scale);
            let gap = px(theme::GAP, scale);
            for col in 1..5 {
                let (a, b) = (g.cell(1, col, 1), g.cell(1, col + 1, 1));
                assert_eq!(b.x - (a.x + a.w), gap);
            }
            for row in 1..3 {
                let (a, b) = (g.cell(row, 1, 1), g.cell(row + 1, 1, 1));
                assert_eq!(b.y - (a.y + a.h), gap);
            }
        }
    }
}
