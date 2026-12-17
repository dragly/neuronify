use glam::{Vec2, Vec3};

use crate::constants::FLOOR_HEIGHT;
use crate::rendering::gpu_types::TileData;
use crate::rendering::tiles::TileShape;
use crate::rendering::Theme;

pub const GRID_DOTS: TileShape = TileShape {
    power: 2.0,
    spacing: 1.0,
};
const SPACING: f32 = 2.0;
const MOST_DOTS: f32 = 6000.0;
const DOT_PER_SPACING: f32 = 0.06;
const LIFT: f32 = 0.02;
const DARK_TINT: Tint = Tint {
    toward: Vec3::ONE,
    rest: 0.14,
    peak: 0.55,
};
const LIGHT_TINT: Tint = Tint {
    toward: Vec3::ZERO,
    rest: 0.5,
    peak: 0.85,
};

struct Tint {
    toward: Vec3,
    rest: f32,
    peak: f32,
}

#[derive(Clone, Copy)]
pub struct FloorGrid {
    pub from: Vec2,
    pub to: Vec2,
    pub flash: f32,
}

pub fn collect_grid(grid: &FloorGrid, theme: Theme) -> Vec<TileData> {
    let size = (grid.to - grid.from).abs();
    let mut spacing = SPACING;
    while size.x * size.y / (spacing * spacing) > MOST_DOTS {
        spacing *= 2.0;
    }
    let radius =
        (DOT_PER_SPACING * spacing * (1.0 + 0.6 * grid.flash)).min(GRID_DOTS.spacing / 2.0);
    let tint = match theme {
        Theme::Dark => DARK_TINT,
        Theme::Light => LIGHT_TINT,
    };
    let color = theme
        .palette()
        .floor
        .lerp(
            tint.toward,
            tint.rest + (tint.peak - tint.rest) * grid.flash,
        )
        .extend(1.0);
    let first = (grid.from.min(grid.to) / spacing).floor().as_ivec2();
    let last = (grid.from.max(grid.to) / spacing).ceil().as_ivec2();
    (first.y..=last.y)
        .flat_map(|row| (first.x..=last.x).map(move |column| (column, row)))
        .map(|(column, row)| TileData {
            position: Vec3::new(
                column as f32 * spacing,
                FLOOR_HEIGHT + LIFT,
                row as f32 * spacing,
            ),
            half_width: radius,
            color,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_view_spreads_the_dots_out() {
        let grid = FloorGrid {
            from: Vec2::splat(-2000.0),
            to: Vec2::splat(2000.0),
            flash: 0.0,
        };
        assert!(collect_grid(&grid, Theme::Dark).len() < 2 * MOST_DOTS as usize);
    }
}
