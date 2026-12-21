use std::cmp::max;
use std::ops::Range;
use std::ops::RangeInclusive;

use crate::grid::BidirectionalIterator as _;
use crate::grid::cell::Flags;
use crate::index::Column;
use crate::index::Dimensions as _;
use crate::index::Line;
use crate::index::Point;
use crate::term::Term;

/// Used to match equal brackets, when performing a bracket-pair selection.
const BRACKET_PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

pub type Match = RangeInclusive<Point>;

impl<T> Term<T> {
    /// Every match of `needle` from top to bottom, never across a hard line break. Case is
    /// ignored unless `needle` has an uppercase char.
    pub fn find_literal(&self, needle: &str) -> Vec<Match> {
        let ignore_case = !needle.chars().any(char::is_uppercase);
        let fold = |c: char| if ignore_case { fold_case(c) } else { c };
        let needle: Vec<char> = needle.chars().map(fold).collect();
        let Some((first, rest)) = needle.split_first() else { return Vec::new() };

        let (mut chars, mut cells, mut matches) = (Vec::new(), Vec::new(), Vec::new());
        let mut line = self.topmost_line();
        while line <= self.bottommost_line() {
            let last = self.flatten_line(line, fold, &mut chars, &mut cells);
            let mut from = 0;
            while let Some(found) = chars[from..].iter().position(|c| c == first) {
                let start = from + found;
                if chars[start + 1..].starts_with(rest) {
                    from = start + needle.len();
                    matches.push(self.cells_to_match(line, &cells, start..from));
                } else {
                    from = start + 1;
                }
            }
            line = last + 1_i32;
        }
        matches
    }

    /// Fills `chars` with the logical line starting at row `first` (rows joined across soft
    /// wraps, wide char spacers skipped) and `cells` with each char's cell offset from that row.
    pub(crate) fn flatten_line(
        &self,
        first: Line,
        map: impl Fn(char) -> char,
        chars: &mut Vec<char>,
        cells: &mut Vec<u32>,
    ) -> Line {
        chars.clear();
        cells.clear();
        let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        let bottommost_line = self.bottommost_line();
        let mut line = first;
        let mut offset = 0;
        loop {
            let row = &self.grid[line][..];
            for cell in row {
                if !cell.flags.intersects(spacers) {
                    chars.push(map(cell.c));
                    cells.push(offset);
                }
                offset += 1;
            }
            if line == bottommost_line || !row.last().is_some_and(|cell| cell.flags.contains(Flags::WRAPLINE)) {
                return line;
            }
            line += 1_i32;
        }
    }

    /// The cells covered by a non-empty char range of a line from `flatten_line`.
    pub(crate) fn cells_to_match(&self, first: Line, cells: &[u32], chars: Range<usize>) -> Match {
        let point = |offset: u32| {
            let offset = offset as usize;
            Point::new(first + (offset / self.columns()) as i32, Column(offset % self.columns()))
        };
        let mut end = point(cells[chars.end - 1]);
        if self.grid[end].flags.contains(Flags::WIDE_CHAR) && end.column < self.last_column() {
            end.column += 1;
        }
        point(cells[chars.start])..=end
    }

    /// Find next matching bracket.
    pub(crate) fn bracket_search(&self, point: Point) -> Option<Point> {
        let start_char = self.grid[point].c;

        // Find the matching bracket we're looking for
        let (forward, end_char) = BRACKET_PAIRS.iter().find_map(|(open, close)| {
            if open == &start_char {
                Some((true, *close))
            } else if close == &start_char {
                Some((false, *open))
            } else {
                None
            }
        })?;

        let mut iter = self.grid.iter_from(point);

        // For every character match that equals the starting bracket, we
        // ignore one bracket of the opposite type.
        let mut skip_pairs = 0;

        loop {
            // Check the next cell
            let cell = if forward { iter.next() } else { iter.prev() };

            // Break if there are no more cells
            let Some(cell) = cell else { break };

            // Check if the bracket matches
            if cell.c == end_char && skip_pairs == 0 {
                return Some(cell.point);
            } else if cell.c == start_char {
                skip_pairs += 1;
            } else if cell.c == end_char {
                skip_pairs -= 1;
            }
        }

        None
    }

    /// Find left end of semantic block.
    #[must_use]
    pub(crate) fn semantic_search_left(&self, point: Point) -> Point {
        match self.inline_search_left(point, self.semantic_escape_chars()) {
            // If we found a match, reverse for at least one cell, skipping over wide cell spacers.
            Ok(point) => {
                let wide_spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
                self.grid
                    .iter_from(point)
                    .find(|cell| !cell.flags.intersects(wide_spacer))
                    .map_or(point, |cell| cell.point)
            }
            Err(point) => point,
        }
    }

    /// Find right end of semantic block.
    #[must_use]
    pub(crate) fn semantic_search_right(&self, point: Point) -> Point {
        match self.inline_search_right(point, self.semantic_escape_chars()) {
            Ok(point) => self.grid.iter_from(point).prev().map_or(point, |cell| cell.point),
            Err(point) => point,
        }
    }

    /// Searching to the left, find the next character contained in `needles`.
    fn inline_search_left(&self, mut point: Point, needles: &str) -> Result<Point, Point> {
        // Limit the starting point to the last line in the history
        point.line = max(point.line, self.topmost_line());

        let mut iter = self.grid.iter_from(point);
        let last_column = self.columns() - 1;

        let wide_spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        while let Some(cell) = iter.prev() {
            if cell.point.column == last_column && !cell.flags.contains(Flags::WRAPLINE) {
                break;
            }

            point = cell.point;

            if !cell.flags.intersects(wide_spacer) && needles.contains(cell.c) {
                return Ok(point);
            }
        }

        Err(point)
    }

    /// Searching to the right, find the next character contained in `needles`.
    fn inline_search_right(&self, mut point: Point, needles: &str) -> Result<Point, Point> {
        // Limit the starting point to the last line in the history
        point.line = max(point.line, self.topmost_line());

        let wide_spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        let last_column = self.columns() - 1;

        // Immediately stop if start point in on line break.
        if point.column == last_column && !self.grid[point].flags.contains(Flags::WRAPLINE) {
            return Err(point);
        }

        for cell in self.grid.iter_from(point) {
            point = cell.point;

            if !cell.flags.intersects(wide_spacer) && needles.contains(cell.c) {
                return Ok(point);
            }

            if point.column == last_column && !cell.flags.contains(Flags::WRAPLINE) {
                break;
            }
        }

        Err(point)
    }

    /// Find the beginning of the current line across linewraps.
    pub(crate) fn line_search_left(&self, mut point: Point) -> Point {
        while point.line > self.topmost_line()
            && self.grid[point.line - 1_i32][self.last_column()].flags.contains(Flags::WRAPLINE)
        {
            point.line -= 1;
        }

        point.column = Column(0);

        point
    }

    /// Find the end of the current line across linewraps.
    pub(crate) fn line_search_right(&self, mut point: Point) -> Point {
        while point.line + 1 < self.screen_lines()
            && self.grid[point.line][self.last_column()].flags.contains(Flags::WRAPLINE)
        {
            point.line += 1;
        }

        point.column = self.last_column();

        point
    }
}

/// Lowercases `c` when its lowercase form is a single char.
fn fold_case(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) => lower,
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::tests::mock_term;

    #[test]
    fn newline_breaking_semantic() {
        let term = mock_term("test abc\r\ndef test");

        // Start at last character.
        let start = term.semantic_search_left(Point::new(Line(0), Column(7)));
        let end = term.semantic_search_right(Point::new(Line(0), Column(7)));
        assert_eq!(start, Point::new(Line(0), Column(5)));
        assert_eq!(end, Point::new(Line(0), Column(7)));

        // Start at first character.
        let start = term.semantic_search_left(Point::new(Line(1), Column(0)));
        let end = term.semantic_search_right(Point::new(Line(1), Column(0)));
        assert_eq!(start, Point::new(Line(1), Column(0)));
        assert_eq!(end, Point::new(Line(1), Column(2)));
    }

    #[test]
    fn fullwidth_semantic() {
        let mut term = mock_term("test－x－test");
        term.config.semantic_escape_chars = "－".into();

        let start = term.semantic_search_left(Point::new(Line(0), Column(6)));
        let end = term.semantic_search_right(Point::new(Line(0), Column(6)));
        assert_eq!(start, Point::new(Line(0), Column(6)));
        assert_eq!(end, Point::new(Line(0), Column(6)));
    }

    fn point(line: i32, column: usize) -> Point {
        Point::new(Line(line), Column(column))
    }

    #[test]
    fn find_literal_joins_wrapped_rows_and_stops_at_line_breaks() {
        let term = mock_term("word word word word w\nord word word wor\r\nd word");

        let matches = term.find_literal("word");
        assert_eq!(matches.len(), 8);
        assert_eq!(matches[4], point(0, 20)..=point(1, 2));
        assert_eq!(matches[7], point(2, 2)..=point(2, 5));
    }

    #[test]
    fn find_literal_is_literal_and_does_not_overlap() {
        let term = mock_term("a.c abc aaa a+");

        assert_eq!(term.find_literal("a.c"), [point(0, 0)..=point(0, 2)]);
        assert_eq!(term.find_literal("aa"), [point(0, 8)..=point(0, 9)]);
        assert_eq!(term.find_literal("a+"), [point(0, 12)..=point(0, 13)]);
        assert_eq!(term.find_literal(""), []);
        assert_eq!(term.find_literal("abcd"), []);
    }

    #[test]
    fn find_literal_ignores_case_without_an_uppercase_char() {
        let term = mock_term("Error error ÉTÉ été");

        assert_eq!(term.find_literal("error").len(), 2);
        assert_eq!(term.find_literal("Error"), [point(0, 0)..=point(0, 4)]);
        assert_eq!(term.find_literal("été").len(), 2);
        assert_eq!(term.find_literal("ÉTÉ"), [point(0, 12)..=point(0, 14)]);
    }

    #[test]
    fn find_literal_covers_wide_chars_with_their_spacers() {
        let term = mock_term("a🦇\n🦇b");
        assert_eq!(term.find_literal("🦇🦇"), [point(0, 1)..=point(1, 1)]);
        assert_eq!(term.find_literal("🦇b"), [point(1, 0)..=point(1, 2)]);

        let term = mock_term("a🦇\nxab");
        assert_eq!(term.find_literal("🦇x"), [point(0, 1)..=point(1, 0)]);

        // The alternate screen can hold a wide char without its spacer in the last column.
        let mut term = mock_term("abY\nxab");
        term.grid[Line(0)][Column(2)].c = '🦇';
        term.grid[Line(0)][Column(2)].flags.insert(Flags::WIDE_CHAR);
        assert_eq!(term.find_literal("🦇x"), [point(0, 2)..=point(1, 0)]);
    }

    #[test]
    fn find_literal_skips_leading_wide_char_spacers() {
        let mut term = mock_term("ab \n🦇c");
        term.grid[Line(0)][Column(2)].flags.insert(Flags::LEADING_WIDE_CHAR_SPACER);

        assert_eq!(term.find_literal("b🦇c"), [point(0, 1)..=point(1, 2)]);
    }

    #[test]
    fn flatten_line_reports_chars_cells_and_the_last_row() {
        let term = mock_term("a🦇\nxyz\r\nq  ");
        let (mut chars, mut cells) = (vec!['s'], vec![9]);

        let last = term.flatten_line(Line(0), |c| c.to_ascii_uppercase(), &mut chars, &mut cells);
        assert_eq!(last, Line(1));
        assert_eq!(chars, ['A', '🦇', 'X', 'Y', 'Z']);
        assert_eq!(cells, [0, 1, 3, 4, 5]);

        // The bottom row ends the line even when it is marked as wrapped.
        let mut term = term;
        term.grid[Line(2)][Column(2)].flags.insert(Flags::WRAPLINE);
        assert_eq!(term.flatten_line(Line(2), |c| c, &mut chars, &mut cells), Line(2));
        assert_eq!(chars, ['q', ' ', ' ']);
    }

    #[test]
    fn cells_to_match_maps_char_ranges_to_points() {
        let term = mock_term("a🦇\nxyz");
        let cells = [0, 1, 3, 4, 5];

        assert_eq!(term.cells_to_match(Line(0), &cells, 0..1), point(0, 0)..=point(0, 0));
        assert_eq!(term.cells_to_match(Line(0), &cells, 1..2), point(0, 1)..=point(0, 2));
        assert_eq!(term.cells_to_match(Line(0), &cells, 1..4), point(0, 1)..=point(1, 1));
    }

    #[test]
    fn fold_case_lowercases_single_char_forms() {
        assert_eq!(fold_case('A'), 'a');
        assert_eq!(fold_case('z'), 'z');
        assert_eq!(fold_case('É'), 'é');
        assert_eq!(fold_case('字'), '字');
        // `İ` lowercases to two chars, so it is kept.
        assert_eq!(fold_case('İ'), 'İ');
    }
}
