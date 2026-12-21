use std::iter;

use crate::ansi::Handler;
use crate::ansi::Processor;
use crate::ansi::StdSyncHandler;

/// The text `input` would leave on a terminal, without styling: a carriage return discards
/// the line written so far.
pub fn strip_ansi_text(input: &[u8]) -> String {
    let mut handler = PlainTextHandler::default();
    let mut processor = Processor::<StdSyncHandler>::default();
    processor.advance(&mut handler, input);
    handler.text
}

#[derive(Default)]
struct PlainTextHandler {
    text: String,
    line_start: usize,
}

impl Handler for PlainTextHandler {
    fn input(&mut self, c: char) {
        self.text.push(c);
    }

    fn linefeed(&mut self) {
        self.text.push('\n');
        self.line_start = self.text.len();
    }

    fn carriage_return(&mut self) {
        self.text.truncate(self.line_start);
    }

    fn put_tab(&mut self, count: u16) {
        self.text.extend(iter::repeat_n('\t', count as usize));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_escape_sequences() {
        assert_eq!(strip_ansi_text(b"\x1b[1;31merror\x1b[0m: bad\n"), "error: bad\n");
        assert_eq!(strip_ansi_text(b"\x1b]0;title\x07a\tb"), "a\tb");
    }

    #[test]
    fn carriage_return_discards_the_current_line() {
        assert_eq!(strip_ansi_text(b"one\n10%\r100%\ntwo"), "one\n100%\ntwo");
    }
}
