use std::ops::Range;
use std::ops::RangeInclusive;
use std::time::Duration;

use language::BufferRow;
use language::BufferSnapshot;
use rope::Point;
use sum_tree::Bias;

pub(crate) const DIAGNOSTICS_UPDATE_DEBOUNCE: Duration = Duration::from_millis(50);

const DIAGNOSTIC_EXPANSION_ROW_LIMIT: u32 = 32;

pub(crate) fn context_range_for_entry(
    range: Range<Point>,
    context: u32,
    snapshot: &BufferSnapshot,
) -> Range<text::Anchor> {
    let expanded_range = enclosing_rows(range.clone(), DIAGNOSTIC_EXPANSION_ROW_LIMIT, snapshot);
    let row_range = expanded_range.unwrap_or(range.start.row..=range.end.row);
    let row_count = row_range.end().saturating_sub(*row_range.start()) + 1;
    let target_row_count = context.saturating_mul(2).saturating_add(1);
    let row_range = if let Some(rows_to_add) = target_row_count.checked_sub(row_count) {
        let rows_before = rows_to_add.div_ceil(2);
        let rows_after = rows_to_add / 2;
        row_range.start().saturating_sub(rows_before)..=row_range.end().saturating_add(rows_after)
    } else {
        row_range
    };
    let range = Range {
        start: Point::new(*row_range.start(), 0),
        end: snapshot.clip_point(Point::new(*row_range.end(), u32::MAX), Bias::Left),
    };
    snapshot.anchor_after(range.start)..snapshot.anchor_before(range.end)
}

/// The rows of the largest token or bracket pair around `input_range` that spans fewer than `max_row_count` rows.
fn enclosing_rows(
    input_range: Range<Point>,
    max_row_count: u32,
    snapshot: &BufferSnapshot,
) -> Option<RangeInclusive<BufferRow>> {
    let mut range = snapshot.point_to_offset(snapshot.clip_point(input_range.start, Bias::Right))
        ..snapshot.point_to_offset(snapshot.clip_point(input_range.end, Bias::Left));
    let mut rows = None;
    while let Some(enclosing) = snapshot.enclosing_range(range) {
        let start_row = snapshot.offset_to_point(enclosing.start).row;
        let end_row = snapshot.offset_to_point(enclosing.end).row;
        if end_row - start_row >= max_row_count {
            break;
        }
        rows = Some(start_row..=end_row);
        range = enclosing;
    }
    rows
}
