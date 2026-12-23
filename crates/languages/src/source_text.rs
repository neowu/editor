/// Each line of `source`, without its line break, and the offset it starts at.
pub(crate) fn lines(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut offset = 0;
    source.split_inclusive('\n').map(move |line| {
        let start = offset;
        offset += line.len();
        (start, line.trim_end_matches(['\n', '\r']))
    })
}

/// The identifier `text` starts with.
pub(crate) fn leading_word(text: &str) -> &str {
    let end = text.find(|char: char| !char.is_alphanumeric() && char != '_').unwrap_or(text.len());
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_carry_their_offsets_and_leading_word_stops_at_punctuation() {
        assert_eq!(lines("a\r\n\nbc").collect::<Vec<_>>(), [(0, "a"), (3, ""), (4, "bc")]);
        assert_eq!(leading_word("test_a(x)"), "test_a");
        assert_eq!(leading_word("(x)"), "");
    }
}
