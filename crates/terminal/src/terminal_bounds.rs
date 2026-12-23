use std::cmp;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::index::Dimensions;
use gpui::Bounds;
use gpui::Pixels;
use gpui::Point as GpuiPoint;
use gpui::Size;
use gpui::px;
use serde::Deserialize;
use serde::Serialize;

const DEBUG_TERMINAL_WIDTH: Pixels = px(500.);

const DEBUG_TERMINAL_HEIGHT: Pixels = px(30.);

const DEBUG_CELL_WIDTH: Pixels = px(5.);

const DEBUG_LINE_HEIGHT: Pixels = px(5.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalBounds {
    pub cell_width: Pixels,
    pub line_height: Pixels,
    pub bounds: Bounds<Pixels>,
}

impl TerminalBounds {
    pub const fn new(line_height: Pixels, cell_width: Pixels, bounds: Bounds<Pixels>) -> Self {
        TerminalBounds { cell_width, line_height, bounds }
    }

    pub fn num_lines(&self) -> usize {
        // `N * line_height / line_height` can be N-epsilon, which floor() would round
        // down, pushing the first line into invisible scrollback.
        let raw = self.bounds.size.height / self.line_height;
        raw.next_up().floor() as usize
    }

    pub fn num_columns(&self) -> usize {
        let raw = self.bounds.size.width / self.cell_width;
        raw.next_up().floor() as usize
    }

    pub(crate) const fn height(&self) -> Pixels {
        self.bounds.size.height
    }

    const fn width(&self) -> Pixels {
        self.bounds.size.width
    }

    pub const fn cell_width(&self) -> Pixels {
        self.cell_width
    }

    pub const fn line_height(&self) -> Pixels {
        self.line_height
    }

    pub(crate) fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.num_lines() as u16,
            num_cols: self.num_columns() as u16,
            cell_width: f32::from(self.cell_width) as u16,
            cell_height: f32::from(self.line_height) as u16,
        }
    }
}

impl Dimensions for TerminalBounds {
    /// Meant to be the back buffer's length, but only resizing uses this trait and
    /// never calls it.
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.num_lines()
    }

    fn columns(&self) -> usize {
        self.num_columns()
    }
}

impl Default for TerminalBounds {
    fn default() -> Self {
        TerminalBounds::new(
            DEBUG_LINE_HEIGHT,
            DEBUG_CELL_WIDTH,
            Bounds {
                origin: GpuiPoint::default(),
                size: Size { width: DEBUG_TERMINAL_WIDTH, height: DEBUG_TERMINAL_HEIGHT },
            },
        )
    }
}

pub(crate) fn normalize_terminal_bounds(mut bounds: TerminalBounds) -> TerminalBounds {
    bounds.bounds.size.height = cmp::max(bounds.line_height, bounds.height());
    bounds.bounds.size.width = cmp::max(bounds.cell_width, bounds.width());
    bounds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_bounds_report_the_grid_size() {
        let bounds = TerminalBounds::default();
        let window_size = bounds.window_size();
        assert_eq!((window_size.num_lines, window_size.num_cols), (6, 100));
        assert_eq!((window_size.cell_width, window_size.cell_height), (5, 5));
        assert_eq!((bounds.screen_lines(), bounds.columns(), bounds.total_lines()), (6, 100, 6));
    }
}
