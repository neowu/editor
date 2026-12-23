use std::num::NonZeroU32;

use multi_buffer::MBTextSummary;
use multi_buffer::MultiBufferSnapshot;
use rope::Point;
use text::Selection;

/// 1-based: a character of 1 means before the first character, as in other editors.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct UserCaretPosition {
    pub(crate) line: NonZeroU32,
    pub(crate) character: NonZeroU32,
}

impl UserCaretPosition {
    pub(crate) fn at_selection_end(selection: &Selection<Point>, snapshot: &MultiBufferSnapshot) -> Self {
        let selection_end = selection.head();
        let (line, character) = if let Some((buffer_snapshot, point)) = snapshot.point_to_buffer_point(selection_end) {
            let line_start = Point::new(point.row, 0);

            let chars_to_last_position =
                buffer_snapshot.text_summary_for_range::<rope::TextSummary, _>(line_start..point).chars as u32;
            (line_start.row, chars_to_last_position)
        } else {
            let line_start = Point::new(selection_end.row, 0);

            let chars_to_last_position =
                snapshot.text_summary_for_range::<MBTextSummary, _>(line_start..selection_end).chars as u32;
            (selection_end.row, chars_to_last_position)
        };

        Self {
            line: NonZeroU32::new(line + 1).expect("added 1"),
            character: NonZeroU32::new(character + 1).expect("added 1"),
        }
    }
}
