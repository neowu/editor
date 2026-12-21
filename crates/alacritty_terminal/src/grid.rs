//! A specialized 2D grid implementation optimized for use in a terminal.

use std::cmp::max;
use std::cmp::min;
use std::ops::Bound;
use std::ops::Deref;
use std::ops::Index;
use std::ops::IndexMut;
use std::ops::Range;
use std::ops::RangeBounds;

use serde::Deserialize;
use serde::Serialize;
use vte::ansi::CharsetIndex;
use vte::ansi::StandardCharset;

use self::storage::Storage;
use crate::grid::cell::Flags;
use crate::index::Column;
use crate::index::Dimensions;
use crate::index::Line;
use crate::index::Point;

pub mod cell;
mod resize;
mod row;
mod storage;

pub use self::row::Row;

/// Trait for determining if a reset should be performed.
pub(crate) trait ResetDiscriminant<T> {
    /// Value based on which equality for the reset will be determined.
    fn discriminant(&self) -> T;
}

impl<T: Copy> ResetDiscriminant<T> for T {
    fn discriminant(&self) -> T {
        *self
    }
}

pub trait GridCell: Sized {
    /// Check if the cell contains any content.
    fn is_empty(&self) -> bool;

    /// Perform an opinionated cell reset based on a template cell.
    fn reset(&mut self, template: &Self);

    fn flags(&self) -> &Flags;
    fn flags_mut(&mut self) -> &mut Flags;
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Cursor<T> {
    /// The location of this cursor.
    pub point: Point,

    /// Template cell when using this cursor.
    pub(crate) template: T,

    /// Currently configured graphic character sets.
    pub(crate) charsets: Charsets,

    /// Tracks if the next call to input will need to first handle wrapping.
    pub(crate) input_needs_wrap: bool,
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Charsets([StandardCharset; 4]);

impl Index<CharsetIndex> for Charsets {
    type Output = StandardCharset;

    fn index(&self, index: CharsetIndex) -> &StandardCharset {
        &self.0[index as usize]
    }
}

impl IndexMut<CharsetIndex> for Charsets {
    fn index_mut(&mut self, index: CharsetIndex) -> &mut StandardCharset {
        &mut self.0[index as usize]
    }
}

#[derive(Debug, Copy, Clone)]
pub enum Scroll {
    Delta(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// Grid based terminal content storage.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Grid<T> {
    /// Current cursor for writing data.
    #[serde(skip)]
    pub cursor: Cursor<T>,

    /// Last saved cursor.
    #[serde(skip)]
    pub(crate) saved_cursor: Cursor<T>,

    /// Lines in the grid. Each row holds a list of cells corresponding to the
    /// columns in that row.
    raw: Storage<T>,

    /// Number of columns.
    columns: usize,

    /// Number of visible lines.
    lines: usize,

    /// Offset of displayed area.
    display_offset: usize,

    /// Maximum number of lines in history.
    max_scroll_limit: usize,
}

impl<T: GridCell + Default + PartialEq> Grid<T> {
    // lint: expect(unused_pub) the ref tests build the expected grid
    pub fn new(lines: usize, columns: usize, max_scroll_limit: usize) -> Grid<T> {
        Grid {
            raw: Storage::with_capacity(lines, columns),
            max_scroll_limit,
            display_offset: 0,
            saved_cursor: Cursor::default(),
            cursor: Cursor::default(),
            lines,
            columns,
        }
    }

    /// Update the size of the scrollback history.
    pub(crate) fn update_history(&mut self, history_size: usize) {
        let current_history_size = self.history_size();
        if current_history_size > history_size {
            self.raw.shrink_lines(current_history_size - history_size);
        }
        self.display_offset = min(self.display_offset, history_size);
        self.max_scroll_limit = history_size;
    }

    pub(crate) fn scroll_display(&mut self, scroll: Scroll) {
        self.display_offset = match scroll {
            Scroll::Delta(count) => min(max((self.display_offset as i32) + count, 0) as usize, self.history_size()),
            Scroll::PageUp => min(self.display_offset + self.lines, self.history_size()),
            Scroll::PageDown => self.display_offset.saturating_sub(self.lines),
            Scroll::Top => self.history_size(),
            Scroll::Bottom => 0,
        };
    }

    fn increase_scroll_limit(&mut self, count: usize) {
        let count = min(count, self.max_scroll_limit - self.history_size());
        if count != 0 {
            self.raw.initialize(count, self.columns);
        }
    }

    fn decrease_scroll_limit(&mut self, count: usize) {
        let count = min(count, self.history_size());
        if count != 0 {
            self.raw.shrink_lines(min(count, self.history_size()));
            self.display_offset = min(self.display_offset, self.history_size());
        }
    }

    #[inline]
    pub(crate) fn scroll_down<D>(&mut self, region: &Range<Line>, positions: usize)
    where
        T: ResetDiscriminant<D>,
        D: PartialEq,
    {
        // When rotating the entire region, just reset everything.
        if region.end - region.start <= positions {
            for i in (region.start.0..region.end.0).map(Line::from) {
                self.raw[i].reset(&self.cursor.template);
            }

            return;
        }

        // Which implementation we can use depends on the existence of a scrollback history.
        if self.max_scroll_limit == 0 {
            // Swap the lines fixed at the bottom to their target positions after rotation.
            let screen_lines = self.screen_lines() as i32;
            for i in (region.end.0..screen_lines).map(Line::from) {
                self.raw.swap(i, i - positions as i32);
            }

            // Rotate the entire line buffer downward.
            self.raw.rotate_down(positions);

            // Ensure all new lines are fully cleared.
            for i in (0..positions).map(Line::from) {
                self.raw[i].reset(&self.cursor.template);
            }

            // Swap the fixed lines at the top back into position.
            for i in (0..region.start.0).map(Line::from) {
                self.raw.swap(i, i + positions);
            }
        } else {
            // Subregion rotation.
            let range = (region.start + positions).0..region.end.0;
            for line in range.rev().map(Line::from) {
                self.raw.swap(line, line - positions);
            }

            let range = region.start.0..(region.start + positions).0;
            for line in range.rev().map(Line::from) {
                self.raw[line].reset(&self.cursor.template);
            }
        }
    }

    /// Move lines at the bottom toward the top.
    pub(crate) fn scroll_up<D>(&mut self, region: &Range<Line>, positions: usize)
    where
        T: ResetDiscriminant<D>,
        D: PartialEq,
    {
        // When rotating the entire region with fixed lines at the top, just reset everything.
        if region.end - region.start <= positions && region.start != 0 {
            for i in (region.start.0..region.end.0).map(Line::from) {
                self.raw[i].reset(&self.cursor.template);
            }

            return;
        }

        // Update display offset when not pinned to active area.
        if self.display_offset != 0 {
            self.display_offset = min(self.display_offset + positions, self.max_scroll_limit);
        }

        // Only rotate the entire history if the active region starts at the top.
        if region.start == 0 {
            // Create scrollback for the new lines.
            self.increase_scroll_limit(positions);

            // Swap the lines fixed at the top to their target positions after rotation.
            for i in (0..region.start.0).rev().map(Line::from) {
                self.raw.swap(i, i + positions);
            }

            // Rotate the entire line buffer upward.
            self.raw.rotate(-(positions as isize));

            // Swap the fixed lines at the bottom back into position.
            let screen_lines = self.screen_lines() as i32;
            for i in (region.end.0..screen_lines).rev().map(Line::from) {
                self.raw.swap(i, i - positions);
            }
        } else {
            // Rotate lines without moving anything into history.
            for i in (region.start.0..region.end.0 - positions as i32).map(Line::from) {
                self.raw.swap(i, i + positions);
            }
        }

        // Ensure all new lines are fully cleared.
        for i in (region.end.0 - positions as i32..region.end.0).map(Line::from) {
            self.raw[i].reset(&self.cursor.template);
        }
    }

    pub(crate) fn clear_viewport<D>(&mut self)
    where
        T: ResetDiscriminant<D>,
        D: PartialEq,
    {
        // Determine how many lines to scroll up by.
        let end = Point::new(Line(self.lines as i32 - 1), Column(self.columns()));
        let mut iter = self.iter_from(end);
        while let Some(cell) = iter.prev() {
            if !cell.is_empty() || cell.point.line < 0 {
                break;
            }
        }
        let positions = (iter.point.line.0 + 1) as usize;
        let region = Line(0)..Line(self.lines as i32);

        // Clear the viewport.
        self.scroll_up(&region, positions);

        // Reset rotated lines.
        for line in (0..(self.lines - positions)).map(Line::from) {
            self.raw[line].reset(&self.cursor.template);
        }
    }

    /// Completely reset the grid state.
    pub(crate) fn reset<D>(&mut self)
    where
        T: ResetDiscriminant<D>,
        D: PartialEq,
    {
        self.clear_history();

        self.saved_cursor = Cursor::default();
        self.cursor = Cursor::default();
        self.display_offset = 0;

        // Reset all visible lines.
        let range = self.topmost_line().0..(self.screen_lines() as i32);
        for line in range.map(Line::from) {
            self.raw[line].reset(&self.cursor.template);
        }
    }
}

impl<T> Grid<T> {
    /// Reset a visible region within the grid.
    pub(crate) fn reset_region<D, R: RangeBounds<Line>>(&mut self, bounds: R)
    where
        T: ResetDiscriminant<D> + GridCell + Default,
        D: PartialEq,
    {
        let start = match bounds.start_bound() {
            Bound::Included(line) => *line,
            Bound::Excluded(line) => *line + 1,
            Bound::Unbounded => Line(0),
        };

        let end = match bounds.end_bound() {
            Bound::Included(line) => *line + 1,
            Bound::Excluded(line) => *line,
            Bound::Unbounded => Line(self.screen_lines() as i32),
        };

        for line in (start.0..end.0).map(Line::from) {
            self.raw[line].reset(&self.cursor.template);
        }
    }

    #[inline]
    pub(crate) fn clear_history(&mut self) {
        // Explicitly purge all lines from history.
        self.raw.shrink_lines(self.history_size());

        // Reset display offset.
        self.display_offset = 0;
    }

    /// This is used only for initializing after loading ref-tests.
    #[inline]
    // lint: expect(unused_pub) the ref tests compare fully initialized grids
    pub fn initialize_all(&mut self)
    where
        T: GridCell + Default,
    {
        // Remove all cached lines to clear them of any content.
        self.truncate();

        // Initialize everything with empty new lines.
        self.raw.initialize(self.max_scroll_limit - self.history_size(), self.columns);
    }

    /// This is used only for truncating before saving ref-tests.
    #[inline]
    // lint: expect(unused_pub) the ref tests compare truncated grids
    pub fn truncate(&mut self) {
        self.raw.truncate();
    }

    /// Iterate over all cells in the grid starting at a specific point.
    #[inline]
    pub(crate) fn iter_from(&self, point: Point) -> GridIterator<'_, T> {
        let end = Point::new(self.bottommost_line(), self.last_column());
        GridIterator { grid: self, point, end }
    }

    /// Iterate over all visible cells.
    #[inline]
    pub(crate) fn display_iter(&self) -> GridIterator<'_, T> {
        let last_column = self.last_column();
        let start = Point::new(Line(-(self.display_offset() as i32) - 1), last_column);
        let end_line = min(start.line + self.screen_lines(), self.bottommost_line());
        let end = Point::new(end_line, last_column);

        GridIterator { grid: self, point: start, end }
    }

    #[inline]
    pub const fn display_offset(&self) -> usize {
        self.display_offset
    }

    #[inline]
    pub(crate) fn cursor_cell(&mut self) -> &mut T {
        let point = self.cursor.point;
        &mut self[point.line][point.column]
    }
}

impl<T: PartialEq> PartialEq for Grid<T> {
    fn eq(&self, other: &Self) -> bool {
        // Compare struct fields and check result of grid comparison.
        self.raw.eq(&other.raw)
            && self.columns.eq(&other.columns)
            && self.lines.eq(&other.lines)
            && self.display_offset.eq(&other.display_offset)
    }
}

impl<T> Index<Line> for Grid<T> {
    type Output = Row<T>;

    #[inline]
    fn index(&self, index: Line) -> &Row<T> {
        &self.raw[index]
    }
}

impl<T> IndexMut<Line> for Grid<T> {
    #[inline]
    fn index_mut(&mut self, index: Line) -> &mut Row<T> {
        &mut self.raw[index]
    }
}

impl<T> Index<Point> for Grid<T> {
    type Output = T;

    #[inline]
    fn index(&self, point: Point) -> &T {
        &self[point.line][point.column]
    }
}

impl<T> IndexMut<Point> for Grid<T> {
    #[inline]
    fn index_mut(&mut self, point: Point) -> &mut T {
        &mut self[point.line][point.column]
    }
}

impl<G> Dimensions for Grid<G> {
    #[inline]
    fn total_lines(&self) -> usize {
        self.raw.len()
    }

    #[inline]
    fn screen_lines(&self) -> usize {
        self.lines
    }

    #[inline]
    fn columns(&self) -> usize {
        self.columns
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indexed<T> {
    pub point: Point,
    pub cell: T,
}

impl<T> Deref for Indexed<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.cell
    }
}

/// Grid cell iterator.
pub struct GridIterator<'a, T> {
    /// Immutable grid reference.
    grid: &'a Grid<T>,

    /// Current position of the iterator within the grid.
    point: Point,

    /// Last cell included in the iterator.
    end: Point,
}

impl<'a, T> GridIterator<'a, T> {
    /// Current iterator position.
    pub(crate) const fn point(&self) -> Point {
        self.point
    }

    /// Cell at the current iterator position.
    pub(crate) fn cell(&self) -> &'a T {
        &self.grid[self.point]
    }
}

impl<'a, T> Iterator for GridIterator<'a, T> {
    type Item = Indexed<&'a T>;

    fn next(&mut self) -> Option<Self::Item> {
        // Stop once we've reached the end of the grid.
        if self.point >= self.end {
            return None;
        }

        match self.point {
            Point { column, .. } if column >= self.grid.last_column() => {
                self.point.column = Column(0);
                self.point.line += 1;
            }
            _ => self.point.column += Column(1),
        }

        Some(Indexed { cell: &self.grid[self.point], point: self.point })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.point >= self.end {
            return (0, Some(0));
        }

        let size = if self.point.line == self.end.line {
            (self.end.column - self.point.column).0
        } else {
            let cols_on_first_line = self.grid.columns.saturating_sub(self.point.column.0 + 1);
            let middle_lines = (self.end.line - self.point.line).0 as usize - 1;
            let cols_on_last_line = self.end.column + 1;

            cols_on_first_line + middle_lines * self.grid.columns + cols_on_last_line.0
        };

        (size, Some(size))
    }
}

/// Bidirectional iterator.
pub(crate) trait BidirectionalIterator: Iterator {
    fn prev(&mut self) -> Option<Self::Item>;
}

impl<T> BidirectionalIterator for GridIterator<'_, T> {
    fn prev(&mut self) -> Option<Self::Item> {
        let topmost_line = self.grid.topmost_line();
        let last_column = self.grid.last_column();

        // Stop once we've reached the end of the grid.
        if self.point <= Point::new(topmost_line, Column(0)) {
            return None;
        }

        match self.point {
            Point { column: Column(0), .. } => {
                self.point.column = last_column;
                self.point.line -= 1;
            }
            _ => self.point.column -= Column(1),
        }

        Some(Indexed { cell: &self.grid[self.point], point: self.point })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::cell::Cell;

    impl GridCell for usize {
        fn is_empty(&self) -> bool {
            *self == 0
        }

        fn reset(&mut self, template: &Self) {
            *self = *template;
        }

        fn flags(&self) -> &Flags {
            panic!("unused");
        }

        fn flags_mut(&mut self) -> &mut Flags {
            panic!("unused");
        }
    }

    // Scroll up moves lines upward.
    #[test]
    fn scroll_up() {
        let mut grid = Grid::<usize>::new(10, 1, 0);
        for i in 0..10 {
            grid[Line(i as i32)][Column(0)] = i;
        }

        grid.scroll_up::<usize>(&(Line(0)..Line(10)), 2);

        assert_eq!(grid[Line(0)][Column(0)], 2);
        assert_eq!(grid[Line(0)].occ, 1);
        assert_eq!(grid[Line(1)][Column(0)], 3);
        assert_eq!(grid[Line(1)].occ, 1);
        assert_eq!(grid[Line(2)][Column(0)], 4);
        assert_eq!(grid[Line(2)].occ, 1);
        assert_eq!(grid[Line(3)][Column(0)], 5);
        assert_eq!(grid[Line(3)].occ, 1);
        assert_eq!(grid[Line(4)][Column(0)], 6);
        assert_eq!(grid[Line(4)].occ, 1);
        assert_eq!(grid[Line(5)][Column(0)], 7);
        assert_eq!(grid[Line(5)].occ, 1);
        assert_eq!(grid[Line(6)][Column(0)], 8);
        assert_eq!(grid[Line(6)].occ, 1);
        assert_eq!(grid[Line(7)][Column(0)], 9);
        assert_eq!(grid[Line(7)].occ, 1);
        assert_eq!(grid[Line(8)][Column(0)], 0); // was 0.
        assert_eq!(grid[Line(8)].occ, 0);
        assert_eq!(grid[Line(9)][Column(0)], 0); // was 1.
        assert_eq!(grid[Line(9)].occ, 0);
    }

    // Scroll down moves lines downward.
    #[test]
    fn scroll_down() {
        let mut grid = Grid::<usize>::new(10, 1, 0);
        for i in 0..10 {
            grid[Line(i as i32)][Column(0)] = i;
        }

        grid.scroll_down::<usize>(&(Line(0)..Line(10)), 2);

        assert_eq!(grid[Line(0)][Column(0)], 0); // was 8.
        assert_eq!(grid[Line(0)].occ, 0);
        assert_eq!(grid[Line(1)][Column(0)], 0); // was 9.
        assert_eq!(grid[Line(1)].occ, 0);
        assert_eq!(grid[Line(2)][Column(0)], 0);
        assert_eq!(grid[Line(2)].occ, 1);
        assert_eq!(grid[Line(3)][Column(0)], 1);
        assert_eq!(grid[Line(3)].occ, 1);
        assert_eq!(grid[Line(4)][Column(0)], 2);
        assert_eq!(grid[Line(4)].occ, 1);
        assert_eq!(grid[Line(5)][Column(0)], 3);
        assert_eq!(grid[Line(5)].occ, 1);
        assert_eq!(grid[Line(6)][Column(0)], 4);
        assert_eq!(grid[Line(6)].occ, 1);
        assert_eq!(grid[Line(7)][Column(0)], 5);
        assert_eq!(grid[Line(7)].occ, 1);
        assert_eq!(grid[Line(8)][Column(0)], 6);
        assert_eq!(grid[Line(8)].occ, 1);
        assert_eq!(grid[Line(9)][Column(0)], 7);
        assert_eq!(grid[Line(9)].occ, 1);
    }

    #[test]
    fn scroll_down_with_history() {
        let mut grid = Grid::<usize>::new(10, 1, 1);
        grid.increase_scroll_limit(1);
        for i in 0..10 {
            grid[Line(i as i32)][Column(0)] = i;
        }

        grid.scroll_down::<usize>(&(Line(0)..Line(10)), 2);

        assert_eq!(grid[Line(0)][Column(0)], 0); // was 8.
        assert_eq!(grid[Line(0)].occ, 0);
        assert_eq!(grid[Line(1)][Column(0)], 0); // was 9.
        assert_eq!(grid[Line(1)].occ, 0);
        assert_eq!(grid[Line(2)][Column(0)], 0);
        assert_eq!(grid[Line(2)].occ, 1);
        assert_eq!(grid[Line(3)][Column(0)], 1);
        assert_eq!(grid[Line(3)].occ, 1);
        assert_eq!(grid[Line(4)][Column(0)], 2);
        assert_eq!(grid[Line(4)].occ, 1);
        assert_eq!(grid[Line(5)][Column(0)], 3);
        assert_eq!(grid[Line(5)].occ, 1);
        assert_eq!(grid[Line(6)][Column(0)], 4);
        assert_eq!(grid[Line(6)].occ, 1);
        assert_eq!(grid[Line(7)][Column(0)], 5);
        assert_eq!(grid[Line(7)].occ, 1);
        assert_eq!(grid[Line(8)][Column(0)], 6);
        assert_eq!(grid[Line(8)].occ, 1);
        assert_eq!(grid[Line(9)][Column(0)], 7);
        assert_eq!(grid[Line(9)].occ, 1);
    }

    // Test that GridIterator works.
    #[test]
    fn iter() {
        let assert_indexed = |value: usize, indexed: Option<Indexed<&usize>>| {
            assert_eq!(Some(&value), indexed.map(|indexed| indexed.cell));
        };

        let mut grid = Grid::<usize>::new(5, 5, 0);
        for i in 0..5 {
            for j in 0..5 {
                grid[Line(i)][Column(j)] = i as usize * 5 + j;
            }
        }

        let mut iter = grid.iter_from(Point::new(Line(0), Column(0)));

        assert_eq!(None, iter.prev());
        assert_indexed(1, iter.next());
        assert_eq!(Column(1), iter.point().column);
        assert_eq!(0, iter.point().line);

        assert_indexed(2, iter.next());
        assert_indexed(3, iter.next());
        assert_indexed(4, iter.next());

        // Test line-wrapping.
        assert_indexed(5, iter.next());
        assert_eq!(Column(0), iter.point().column);
        assert_eq!(1, iter.point().line);

        assert_indexed(4, iter.prev());
        assert_eq!(Column(4), iter.point().column);
        assert_eq!(0, iter.point().line);

        // Make sure iter.cell() returns the current iterator position.
        assert_eq!(&4, iter.cell());

        // Test that iter ends at end of grid.
        let mut final_iter = grid.iter_from(Point { line: Line(4), column: Column(4) });
        assert_eq!(None, final_iter.next());
        assert_indexed(23, final_iter.prev());
    }

    #[test]
    fn shrink_reflow() {
        let mut grid = Grid::<Cell>::new(1, 5, 2);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = cell('2');
        grid[Line(0)][Column(2)] = cell('3');
        grid[Line(0)][Column(3)] = cell('4');
        grid[Line(0)][Column(4)] = cell('5');

        grid.resize(true, 1, 2);

        assert_eq!(grid.total_lines(), 3);

        assert_eq!(grid[Line(-2)].len(), 2);
        assert_eq!(grid[Line(-2)][Column(0)], cell('1'));
        assert_eq!(grid[Line(-2)][Column(1)], wrap_cell('2'));

        assert_eq!(grid[Line(-1)].len(), 2);
        assert_eq!(grid[Line(-1)][Column(0)], cell('3'));
        assert_eq!(grid[Line(-1)][Column(1)], wrap_cell('4'));

        assert_eq!(grid[Line(0)].len(), 2);
        assert_eq!(grid[Line(0)][Column(0)], cell('5'));
        assert_eq!(grid[Line(0)][Column(1)], Cell::default());
    }

    #[test]
    fn shrink_reflow_twice() {
        let mut grid = Grid::<Cell>::new(1, 5, 2);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = cell('2');
        grid[Line(0)][Column(2)] = cell('3');
        grid[Line(0)][Column(3)] = cell('4');
        grid[Line(0)][Column(4)] = cell('5');

        grid.resize(true, 1, 4);
        grid.resize(true, 1, 2);

        assert_eq!(grid.total_lines(), 3);

        assert_eq!(grid[Line(-2)].len(), 2);
        assert_eq!(grid[Line(-2)][Column(0)], cell('1'));
        assert_eq!(grid[Line(-2)][Column(1)], wrap_cell('2'));

        assert_eq!(grid[Line(-1)].len(), 2);
        assert_eq!(grid[Line(-1)][Column(0)], cell('3'));
        assert_eq!(grid[Line(-1)][Column(1)], wrap_cell('4'));

        assert_eq!(grid[Line(0)].len(), 2);
        assert_eq!(grid[Line(0)][Column(0)], cell('5'));
        assert_eq!(grid[Line(0)][Column(1)], Cell::default());
    }

    #[test]
    fn shrink_reflow_empty_cell_inside_line() {
        let mut grid = Grid::<Cell>::new(1, 5, 3);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = Cell::default();
        grid[Line(0)][Column(2)] = cell('3');
        grid[Line(0)][Column(3)] = cell('4');
        grid[Line(0)][Column(4)] = Cell::default();

        grid.resize(true, 1, 2);

        assert_eq!(grid.total_lines(), 2);

        assert_eq!(grid[Line(-1)].len(), 2);
        assert_eq!(grid[Line(-1)][Column(0)], cell('1'));
        assert_eq!(grid[Line(-1)][Column(1)], wrap_cell(' '));

        assert_eq!(grid[Line(0)].len(), 2);
        assert_eq!(grid[Line(0)][Column(0)], cell('3'));
        assert_eq!(grid[Line(0)][Column(1)], cell('4'));

        grid.resize(true, 1, 1);

        assert_eq!(grid.total_lines(), 4);

        assert_eq!(grid[Line(-3)].len(), 1);
        assert_eq!(grid[Line(-3)][Column(0)], wrap_cell('1'));

        assert_eq!(grid[Line(-2)].len(), 1);
        assert_eq!(grid[Line(-2)][Column(0)], wrap_cell(' '));

        assert_eq!(grid[Line(-1)].len(), 1);
        assert_eq!(grid[Line(-1)][Column(0)], wrap_cell('3'));

        assert_eq!(grid[Line(0)].len(), 1);
        assert_eq!(grid[Line(0)][Column(0)], cell('4'));
    }

    #[test]
    fn grow_reflow() {
        let mut grid = Grid::<Cell>::new(2, 2, 0);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = wrap_cell('2');
        grid[Line(1)][Column(0)] = cell('3');
        grid[Line(1)][Column(1)] = Cell::default();

        grid.resize(true, 2, 3);

        assert_eq!(grid.total_lines(), 2);

        assert_eq!(grid[Line(0)].len(), 3);
        assert_eq!(grid[Line(0)][Column(0)], cell('1'));
        assert_eq!(grid[Line(0)][Column(1)], cell('2'));
        assert_eq!(grid[Line(0)][Column(2)], cell('3'));

        // Make sure rest of grid is empty.
        assert_eq!(grid[Line(1)].len(), 3);
        assert_eq!(grid[Line(1)][Column(0)], Cell::default());
        assert_eq!(grid[Line(1)][Column(1)], Cell::default());
        assert_eq!(grid[Line(1)][Column(2)], Cell::default());
    }

    #[test]
    fn grow_reflow_multiline() {
        let mut grid = Grid::<Cell>::new(3, 2, 0);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = wrap_cell('2');
        grid[Line(1)][Column(0)] = cell('3');
        grid[Line(1)][Column(1)] = wrap_cell('4');
        grid[Line(2)][Column(0)] = cell('5');
        grid[Line(2)][Column(1)] = cell('6');

        grid.resize(true, 3, 6);

        assert_eq!(grid.total_lines(), 3);

        assert_eq!(grid[Line(0)].len(), 6);
        assert_eq!(grid[Line(0)][Column(0)], cell('1'));
        assert_eq!(grid[Line(0)][Column(1)], cell('2'));
        assert_eq!(grid[Line(0)][Column(2)], cell('3'));
        assert_eq!(grid[Line(0)][Column(3)], cell('4'));
        assert_eq!(grid[Line(0)][Column(4)], cell('5'));
        assert_eq!(grid[Line(0)][Column(5)], cell('6'));

        // Make sure rest of grid is empty.
        for r in (1..3).map(Line::from) {
            assert_eq!(grid[r].len(), 6);
            for c in 0..6 {
                assert_eq!(grid[r][Column(c)], Cell::default());
            }
        }
    }

    #[test]
    fn grow_reflow_disabled() {
        let mut grid = Grid::<Cell>::new(2, 2, 0);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = wrap_cell('2');
        grid[Line(1)][Column(0)] = cell('3');
        grid[Line(1)][Column(1)] = Cell::default();

        grid.resize(false, 2, 3);

        assert_eq!(grid.total_lines(), 2);

        assert_eq!(grid[Line(0)].len(), 3);
        assert_eq!(grid[Line(0)][Column(0)], cell('1'));
        assert_eq!(grid[Line(0)][Column(1)], wrap_cell('2'));
        assert_eq!(grid[Line(0)][Column(2)], Cell::default());

        assert_eq!(grid[Line(1)].len(), 3);
        assert_eq!(grid[Line(1)][Column(0)], cell('3'));
        assert_eq!(grid[Line(1)][Column(1)], Cell::default());
        assert_eq!(grid[Line(1)][Column(2)], Cell::default());
    }

    #[test]
    fn shrink_reflow_disabled() {
        let mut grid = Grid::<Cell>::new(1, 5, 2);
        grid[Line(0)][Column(0)] = cell('1');
        grid[Line(0)][Column(1)] = cell('2');
        grid[Line(0)][Column(2)] = cell('3');
        grid[Line(0)][Column(3)] = cell('4');
        grid[Line(0)][Column(4)] = cell('5');

        grid.resize(false, 1, 2);

        assert_eq!(grid.total_lines(), 1);

        assert_eq!(grid[Line(0)].len(), 2);
        assert_eq!(grid[Line(0)][Column(0)], cell('1'));
        assert_eq!(grid[Line(0)][Column(1)], cell('2'));
    }

    #[test]
    fn accurate_size_hint() {
        let grid = Grid::<Cell>::new(5, 5, 2);

        size_hint_matches_count(grid.iter_from(Point::new(Line(0), Column(0))));
        size_hint_matches_count(grid.iter_from(Point::new(Line(2), Column(3))));
        size_hint_matches_count(grid.iter_from(Point::new(Line(4), Column(4))));
        size_hint_matches_count(grid.iter_from(Point::new(Line(4), Column(2))));
        size_hint_matches_count(grid.iter_from(Point::new(Line(10), Column(10))));
        size_hint_matches_count(grid.iter_from(Point::new(Line(2), Column(10))));

        let mut iterator = grid.iter_from(Point::new(Line(3), Column(1)));
        iterator.next();
        iterator.next();
        size_hint_matches_count(iterator);

        size_hint_matches_count(grid.display_iter());
    }

    fn size_hint_matches_count<T>(iter: impl Iterator<Item = T>) {
        let iterator = iter.into_iter();
        let (lower, upper) = iterator.size_hint();
        let count = iterator.count();
        assert_eq!(lower, count);
        assert_eq!(upper, Some(count));
    }

    // https://github.com/rust-lang/rust-clippy/pull/6375
    #[allow(clippy::all)]
    fn cell(c: char) -> Cell {
        let mut cell = Cell::default();
        cell.c = c;
        cell
    }

    fn wrap_cell(c: char) -> Cell {
        let mut cell = cell(c);
        cell.flags.insert(Flags::WRAPLINE);
        cell
    }

    impl Dimensions for (usize, usize) {
        fn total_lines(&self) -> usize {
            self.0
        }

        fn screen_lines(&self) -> usize {
            self.0
        }

        fn columns(&self) -> usize {
            self.1
        }
    }
}
