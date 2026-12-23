use std::mem;
use std::ops::Range;

use exception::Exception;
use exception::exception;
use rope::PointUtf16;
use rope::Unclipped;

pub const fn point_to_lsp(point: PointUtf16) -> lsp_types::Position {
    lsp_types::Position::new(point.row, point.column)
}

pub const fn point_from_lsp(point: lsp_types::Position) -> Unclipped<PointUtf16> {
    Unclipped(PointUtf16::new(point.line, point.character))
}

pub fn range_to_lsp(range: Range<PointUtf16>) -> Result<lsp_types::Range, Exception> {
    if !(range.start <= range.end) {
        return Err(exception!("Inverted range provided to an LSP request: {:?}-{:?}", range.start, range.end));
    }
    Ok(lsp_types::Range { start: point_to_lsp(range.start), end: point_to_lsp(range.end) })
}

pub fn range_from_lsp(range: lsp_types::Range) -> Range<Unclipped<PointUtf16>> {
    let mut start = point_from_lsp(range.start);
    let mut end = point_from_lsp(range.end);
    if start > end {
        // Not logged: completions produce enough of these to hang the main thread on log writes (#36223).
        mem::swap(&mut start, &mut end);
    }
    start..end
}
