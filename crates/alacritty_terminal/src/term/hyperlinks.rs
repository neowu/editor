//! Finds the URL or file path under a grid point: OSC 8 links first, then URLs, then paths.

use std::ops::Index as _;
use std::ops::Range;

use url::Url;

use crate::event::EventListener;
use crate::index::Boundary;
use crate::index::Dimensions as _;
use crate::index::Point;
use crate::term::Term;
use crate::term::search::Match;

const URL_SCHEMES: [&str; 13] = [
    "ipfs:",
    "ipns:",
    "magnet:",
    "mailto:",
    "gemini://",
    "gopher://",
    "https://",
    "http://",
    "news:",
    "file://",
    "git://",
    "ssh:",
    "ftp://",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HyperlinkMatch {
    /// The URL, or the path with any `:line:column` suffix.
    pub text: String,
    pub is_url: bool,
    pub range: Match,
}

/// The link at `point`, which is clamped to the grid.
pub fn hyperlink_at<T: EventListener>(term: &Term<T>, point: Point) -> Option<HyperlinkMatch> {
    let point = point.grid_clamp(term, Boundary::Grid);
    let grid = term.grid();
    let link = grid.index(point).hyperlink();
    let found_word = if let Some(ref url) = link {
        let mut min_index = point;
        loop {
            let new_min_index = min_index.sub(term, Boundary::Cursor, 1);
            if new_min_index == min_index || grid.index(new_min_index).hyperlink() != link {
                break;
            }
            min_index = new_min_index;
        }

        let mut max_index = point;
        loop {
            let new_max_index = max_index.add(term, Boundary::Cursor, 1);
            if new_max_index == max_index || grid.index(new_max_index).hyperlink() != link {
                break;
            }
            max_index = new_max_index;
        }

        let url = url.uri().to_owned();
        let url_match = min_index..=max_index;

        Some((url, true, url_match))
    } else {
        let first = term.line_search_left(point).line;
        let (mut chars, mut cells) = (Vec::new(), Vec::new());
        term.flatten_line(first, |c| if c == '\t' { ' ' } else { c }, &mut chars, &mut cells);
        let offset = (point.line.0 - first.0) as usize * term.columns() + point.column.0;
        let hovered = cells.partition_point(|cell| *cell as usize <= offset).checked_sub(1)?;
        let to_match = |range: Range<usize>| {
            Some(term.cells_to_match(first, &cells, range)).filter(|range| range.contains(&point))
        };

        if let Some(url_match) = url_range(&chars, hovered).and_then(to_match) {
            let url = term.bounds_to_string(*url_match.start(), *url_match.end());
            let (url, url_match) = sanitize_url_punctuation(url, url_match, term);
            Some((url, true, url_match))
        } else {
            let link = path_link(&chars, hovered)?;
            let mut path: String = chars[link.path].iter().collect();
            if let Some(line) = link.line {
                path.push(':');
                path.push_str(&line.to_string());
            }
            Some((path, false, to_match(link.link)?))
        }
    };

    found_word.map(|(maybe_url_or_path, is_url, range)| normalize_hyperlink_match(maybe_url_or_path, is_url, range))
}

fn normalize_hyperlink_match(maybe_url_or_path: String, is_url: bool, range: Match) -> HyperlinkMatch {
    if is_url {
        // Treat "file://" IRIs like paths so trailing line numbers are handled.
        if maybe_url_or_path.starts_with("file://") {
            if let Ok(url) = Url::parse(&maybe_url_or_path) {
                if let Ok(path) = url.to_file_path() {
                    return HyperlinkMatch { text: path.to_string_lossy().into_owned(), is_url: false, range };
                } else if let Some(path) = try_osc8_url_to_path(&url) {
                    return HyperlinkMatch { text: path, is_url: false, range };
                }
            }
            // Fallback: strip file:// prefix if URL parsing fails
            let path = maybe_url_or_path.strip_prefix("file://").unwrap_or(&maybe_url_or_path);
            HyperlinkMatch { text: path.to_owned(), is_url: false, range }
        } else {
            HyperlinkMatch { text: maybe_url_or_path, is_url: true, range }
        }
    } else {
        HyperlinkMatch { text: maybe_url_or_path, is_url: false, range }
    }
}

// OSC 8 mandates that file:// URIs must be encoded as file://{host}{path}
// We need to skip the {host} part if it's set
fn try_osc8_url_to_path(url: &Url) -> Option<String> {
    use percent_encoding::percent_decode;
    if url.scheme() != "file" {
        return None;
    }

    let bytes =
        url.path_segments()?.skip(1).flat_map(|segment| percent_decode(segment.as_bytes())).collect::<Vec<u8>>();
    bytes.try_into().ok()
}

fn sanitize_url_punctuation<T: EventListener>(url: String, url_match: Match, term: &Term<T>) -> (String, Match) {
    let mut sanitized_url = url;
    let mut chars_trimmed = 0;

    // Count parentheses in the URL
    let (open_parens, mut close_parens) = sanitized_url.chars().fold((0, 0), |(opens, closes), c| match c {
        '(' => (opens + 1, closes),
        ')' => (opens, closes + 1),
        _ => (opens, closes),
    });

    // Remove trailing characters that shouldn't be at the end of URLs
    while let Some(last_char) = sanitized_url.chars().last() {
        let should_remove = match last_char {
            // Allowed in URLs but frequently used as plain-text delimiters, so not
            // treated as part of a URL at its end.
            '.' | ',' | ':' | ';' | '(' => true,
            ')' if close_parens > open_parens => {
                close_parens -= 1;

                true
            }
            _ => false,
        };

        if should_remove {
            sanitized_url.pop();
            chars_trimmed += 1;
        } else {
            break;
        }
    }

    if chars_trimmed > 0 {
        let new_end = url_match.end().sub(term, Boundary::Grid, chars_trimmed);
        let sanitized_match = Match::new(*url_match.start(), new_end);
        (sanitized_url, sanitized_match)
    } else {
        (sanitized_url, url_match)
    }
}

/// The URL around `hovered`: from the first scheme in the run of URL chars to the end of the run.
fn url_range(chars: &[char], hovered: usize) -> Option<Range<usize>> {
    if !is_url_char(chars[hovered]) {
        return None;
    }
    let start = chars[..hovered].iter().rposition(|c| !is_url_char(*c)).map_or(0, |index| index + 1);
    let end = chars[hovered..].iter().position(|c| !is_url_char(*c)).map_or(chars.len(), |index| hovered + index);
    // Every scheme has one colon and something must follow the scheme, so only colons are tried.
    let scheme_start = (start..end).filter(|at| chars[*at] == ':').find_map(|colon| {
        URL_SCHEMES.iter().find_map(|scheme| {
            let scheme_start = colon.checked_sub(scheme.find(':')?).filter(|scheme_start| *scheme_start >= start)?;
            let rest = &chars[scheme_start..end];
            (rest.len() > scheme.len() && scheme.chars().zip(rest).all(|(s, c)| s == *c)).then_some(scheme_start)
        })
    })?;
    (scheme_start <= hovered).then_some(scheme_start..end)
}

const fn is_url_char(c: char) -> bool {
    !(c.is_control()
        || c.is_whitespace()
        || matches!(c, '<' | '>' | '"' | '{' | '|' | '}' | '^' | '⟨' | '⟩' | '`' | '\''))
}

/// Char ranges of a path link in a flattened line.
#[derive(Debug, Eq, PartialEq)]
struct PathLink {
    link: Range<usize>,
    path: Range<usize>,
    line: Option<u32>,
}

/// The path link around `hovered`. A line with Python traceback frames links only those.
fn path_link(chars: &[char], hovered: usize) -> Option<PathLink> {
    let frames = python_frames(chars);
    let mut found = if frames.is_empty() {
        let path = plain_path(chars, hovered)?;
        PathLink { link: path.clone(), path, line: None }
    } else {
        frames.into_iter().find(|frame| frame.link.contains(&hovered))?
    };

    // Strip delimiter parens like `Update(.claude/SKILL.md)`, mirroring
    // `sanitize_url_punctuation` for trailing `)` in URLs.
    if let Some(trim) = first_unbalanced_open_paren(&chars[found.path.clone()]) {
        found.path.start += trim;
        found.link.start = found.link.start.max(found.path.start);
    }
    found.link.contains(&hovered).then_some(found)
}

/// Every `File "<path>", line <number>` in the line.
fn python_frames(chars: &[char]) -> Vec<PathLink> {
    const OPEN: [char; 6] = ['F', 'i', 'l', 'e', ' ', '"'];
    const LINE: [char; 8] = ['"', ',', ' ', 'l', 'i', 'n', 'e', ' '];

    let mut frames = Vec::new();
    let mut from = 0;
    while let Some(found) = chars[from..].iter().position(|c| *c == OPEN[0]) {
        let start = from + found;
        if !chars[start..].starts_with(&OPEN) {
            from = start + 1;
            continue;
        }
        let path_start = start + OPEN.len();
        let Some(path_len) = chars[path_start..].iter().position(|c| *c == '"') else { break };
        let quote = path_start + path_len;
        let number_start = quote + LINE.len();
        let number_len = if chars[quote..].starts_with(&LINE) { digits(&chars[number_start..]) } else { 0 };
        if path_len == 0 || number_len == 0 {
            // Any `File "` whose path would end at this quote fails the same way.
            from = (start + 1).max(quote + 1 - OPEN.len());
            continue;
        }

        from = number_start + number_len;
        let line = chars[number_start..from].iter().collect::<String>().parse().ok();
        frames.push(PathLink { link: start..from, path: path_start..quote, line });
    }
    frames
}

/// The plain path around `hovered`, with any line/column suffix. Paths never hold a space, so
/// only the word around `hovered` is scanned, taking paths left to right.
fn plain_path(chars: &[char], hovered: usize) -> Option<Range<usize>> {
    let start = chars[..hovered].iter().rposition(|c| *c == ' ').map_or(0, |index| index + 1);
    let end = chars[hovered..].iter().position(|c| *c == ' ').map_or(chars.len(), |index| hovered + index);
    let word = &chars[start..end];
    let body_ends = path_body_ends(word);
    let mut at = 0;
    while start + at <= hovered && at < word.len() {
        match path_end(word, &body_ends, at) {
            Some(path_end) if hovered < start + path_end => return Some(start + at..start + path_end),
            Some(path_end) => at = path_end,
            None => at += 1,
        }
    }
    None
}

/// For each index of a space-free `word`, the end of the longest path whose second char is at
/// that index, zero when there is none. Computed right to left so a scan stays linear.
fn path_body_ends(word: &[char]) -> Vec<usize> {
    let mut ends = vec![0; word.len() + 2];
    for at in (0..word.len()).rev() {
        let c = word[at];
        let step = match c {
            // A colon or paren stays in the path unless a digit, paren or the end follows.
            ':' | '(' => usize::from(word.get(at + 1).is_some_and(|next| !matches!(next, '0'..='9' | '(' | ')'))) * 2,
            _ => 1,
        };
        let later = if step == 0 { 0 } else { ends[at + step] };
        // A path does not end with a closing delimiter or punctuation.
        let can_end = !matches!(c, '(' | ')' | '}' | ']' | '>' | '"' | '\'' | '`' | '.' | ',' | ';' | ':');
        ends[at] = if later != 0 {
            later
        } else if can_end {
            at + 1
        } else {
            0
        };
    }
    ends
}

/// The end of the longest path starting at `start`, suffix included.
fn path_end(word: &[char], body_ends: &[usize], start: usize) -> Option<usize> {
    let first = word[start];
    let is_box_drawing = ('\u{2500}'..='\u{257F}').contains(&first);
    // A path of two or more chars does not start with an opening delimiter.
    let body_end = if matches!(first, '(' | '{' | '[' | '<' | '"' | '\'' | '`') || is_box_drawing {
        0
    } else {
        body_ends[start + 1]
    };
    let is_single_char_path = !is_box_drawing
        && !matches!(first, '(' | ')' | '{' | '}' | '[' | ']' | '<' | '>' | '"' | '\'' | '`' | '.' | ',' | ';' | ':');
    let end = if body_end != 0 {
        body_end
    } else if is_single_char_path {
        start + 1
    } else {
        return None;
    };
    Some(end + position_suffix_len(&word[end..]))
}

/// The length of a leading `:line`, `:line:column`, `(line)` or `(line,column)`, zero without one.
fn position_suffix_len(chars: &[char]) -> usize {
    let colons = chars.iter().take_while(|c| **c == ':').count();
    let line = digits(&chars[colons..]);
    if colons > 0 && line > 0 {
        let len = colons + line;
        let column = if chars.get(len) == Some(&':') { digits(&chars[len + 1..]) } else { 0 };
        return if column > 0 { len + 1 + column } else { len };
    }

    let mut len = usize::from(colons > 0);
    if chars.get(len) != Some(&'(') {
        return 0;
    }
    len += 1;
    let line = digits(&chars[len..]);
    if line == 0 {
        return 0;
    }
    len += line;
    if matches!(chars.get(len), Some(',' | ':')) {
        let column = digits(&chars[len + 1..]);
        if column > 0 {
            len += 1 + column;
        }
    }
    if chars.get(len) == Some(&')') { len + 1 } else { 0 }
}

fn digits(chars: &[char]) -> usize {
    chars.iter().take_while(|c| c.is_ascii_digit()).count()
}

/// Strips prefixes like `Update(` from path matches while keeping balanced parens
/// in filenames like `file(copy).txt`.
fn first_unbalanced_open_paren(chars: &[char]) -> Option<usize> {
    let mut balance: i32 = 0;
    let mut first_unmatched = None;
    for (i, c) in chars.iter().enumerate() {
        match c {
            '(' => {
                if balance == 0 {
                    first_unmatched = Some(i + 1);
                }
                balance += 1;
            }
            ')' => {
                balance -= 1;
                if balance <= 0 {
                    balance = 0;
                    first_unmatched = None;
                }
            }
            _ => {}
        }
    }
    first_unmatched.filter(|_| balance > 0)
}

#[cfg(test)]
mod tests {
    use vte::ansi::Hyperlink as VteHyperlink;

    use super::*;
    use crate::grid::cell::Flags;
    use crate::grid::cell::Hyperlink;
    use crate::index::Column;
    use crate::index::Line;
    use crate::term::tests::mock_term;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    fn point(line: i32, column: usize) -> Point {
        Point::new(Line(line), Column(column))
    }

    #[test]
    fn hyperlink_at_finds_urls_then_paths() {
        let term =
            mock_term("see https://example.com/a(b). ok\r\nerror at src/main.rs:10:5.\r\nopen file:///tmp/a.txt");

        let url = hyperlink_at(&term, point(0, 8)).unwrap();
        assert_eq!(
            url,
            HyperlinkMatch {
                text: "https://example.com/a(b)".to_owned(),
                is_url: true,
                range: point(0, 4)..=point(0, 27)
            }
        );
        // The trimmed full stop still belongs to the link's hover area.
        assert_eq!(hyperlink_at(&term, point(0, 28)), Some(url));

        let path = hyperlink_at(&term, point(1, 12)).unwrap();
        assert_eq!(
            path,
            HyperlinkMatch { text: "src/main.rs:10:5".to_owned(), is_url: false, range: point(1, 9)..=point(1, 24) }
        );

        let file_url = hyperlink_at(&term, point(2, 8)).unwrap();
        assert_eq!((file_url.text.as_str(), file_url.is_url), ("/tmp/a.txt", false));

        assert_eq!(hyperlink_at(&term, point(0, 3)), None);
        assert_eq!(hyperlink_at(&term, point(1, 26)), None);
    }

    #[test]
    fn hyperlink_at_follows_wrapped_rows_and_wide_chars() {
        let term = mock_term("at src/mai\nn.rs:7 xy\r\n字/a.rs 字");

        let path = hyperlink_at(&term, point(1, 1)).unwrap();
        assert_eq!(
            path,
            HyperlinkMatch { text: "src/main.rs:7".to_owned(), is_url: false, range: point(0, 3)..=point(1, 5) }
        );

        // Hovering the spacer of a wide char hits the char.
        let wide = hyperlink_at(&term, point(2, 1)).unwrap();
        assert_eq!(
            wide,
            HyperlinkMatch { text: "字/a.rs".to_owned(), is_url: false, range: point(2, 0)..=point(2, 6) }
        );
        let ends_wide = hyperlink_at(&term, point(2, 9)).unwrap();
        assert_eq!(ends_wide.range, point(2, 8)..=point(2, 9));
    }

    #[test]
    fn hyperlink_at_reads_tabs_as_spaces_and_python_frames() {
        let mut term = mock_term("a/b.rs c");
        term.grid[Line(0)][Column(6)].c = '\t';
        assert_eq!(hyperlink_at(&term, point(0, 2)).unwrap().range, point(0, 0)..=point(0, 5));
        assert_eq!(hyperlink_at(&term, point(0, 6)), None);

        // A skipped spacer cell does not shift the link's cells.
        let mut term = mock_term("a/b.rs c  File \"x y.py\", line 12, in z");
        term.grid[Line(0)][Column(8)].flags.insert(Flags::LEADING_WIDE_CHAR_SPACER);
        let frame = hyperlink_at(&term, point(0, 20)).unwrap();
        assert_eq!(
            frame,
            HyperlinkMatch { text: "x y.py:12".to_owned(), is_url: false, range: point(0, 10)..=point(0, 31) }
        );
        // Only the frame is a link on a traceback line.
        assert_eq!(hyperlink_at(&term, point(0, 2)), None);
    }

    #[test]
    fn hyperlink_at_prefers_osc8_links_and_clamps_the_point() {
        let mut term = mock_term("docs here\r\nsrc/lib.rs");
        let link: Hyperlink = VteHyperlink { id: None, uri: "https://osc8.example".to_owned() }.into();
        for column in 0..4 {
            term.grid[Line(0)][Column(column)].set_hyperlink(Some(link.clone()));
        }

        let osc8 = hyperlink_at(&term, point(0, 2)).unwrap();
        assert_eq!(
            osc8,
            HyperlinkMatch { text: "https://osc8.example".to_owned(), is_url: true, range: point(0, 0)..=point(0, 3) }
        );

        let above_the_grid = hyperlink_at(&term, Point::new(Line(-50), Column(500)));
        assert_eq!(above_the_grid, Some(osc8));
    }

    #[test]
    fn url_range_starts_at_the_first_scheme_of_the_run() {
        let line = chars("xhttps://a.b/http://c <ssh:host> http:// HTTPS://x mailto: news:a");
        assert_eq!(url_range(&line, 5), Some(1..21));
        assert_eq!(url_range(&line, 20), Some(1..21));
        // Before the scheme, on a delimiter, and in a run without a scheme.
        assert_eq!(url_range(&line, 0), None);
        assert_eq!(url_range(&line, 21), None);
        assert_eq!(url_range(&line, 22), None);
        assert_eq!(url_range(&line, 25), Some(23..31));
        // A scheme needs something after it, and is case sensitive.
        assert_eq!(url_range(&line, 35), None);
        assert_eq!(url_range(&line, 43), None);
        assert_eq!(url_range(&line, 53), None);
        assert_eq!(url_range(&line, 64), Some(59..65));
    }

    #[test]
    fn is_url_char_rejects_delimiters_controls_and_whitespace() {
        for c in ['a', '/', ':', '(', ')', '[', ']', '.', '字', '~', '\\'] {
            assert!(is_url_char(c), "{c:?}");
        }
        for c in [
            ' ', '\t', '\u{0}', '\u{7f}', '\u{9f}', '\u{a0}', '\u{3000}', '<', '>', '"', '{', '|', '}', '^', '⟨', '⟩',
            '`', '\'',
        ] {
            assert!(!is_url_char(c), "{c:?}");
        }
    }

    #[test]
    fn path_link_takes_frames_first_and_strips_unbalanced_parens() {
        let line = chars("Update(.claude/SKILL.md) file(copy).txt");
        assert_eq!(path_link(&line, 10), Some(PathLink { link: 7..23, path: 7..23, line: None }));
        assert_eq!(path_link(&line, 3), None);
        assert_eq!(path_link(&line, 30), Some(PathLink { link: 25..39, path: 25..39, line: None }));
        assert_eq!(path_link(&line, 24), None);

        let line = chars("a/b File \"c(d.py\", line 3 e/f");
        assert_eq!(path_link(&line, 20), Some(PathLink { link: 12..25, path: 12..16, line: Some(3) }));
        assert_eq!(path_link(&line, 5), None);
        assert_eq!(path_link(&line, 1), None);
        assert_eq!(path_link(&line, 27), None);
    }

    #[test]
    fn python_frames_finds_every_frame() {
        let line = chars("  File \"a/b.py\", line 12, in File \"c d.py\", line 7");
        assert_eq!(
            python_frames(&line),
            [
                PathLink { link: 2..24, path: 8..14, line: Some(12) },
                PathLink { link: 29..50, path: 35..41, line: Some(7) },
            ]
        );

        // An empty path, a missing number and an unclosed quote are no frames.
        assert_eq!(python_frames(&chars("File \"\", line 3 File \"x\", line  File \"y")), []);
        assert_eq!(python_frames(&chars("file \"x\", line 3")), []);
        // A frame may start inside a failed one, and a number too large for a line is dropped.
        assert_eq!(
            python_frames(&chars("File \"File \"z\", line 99999999999")),
            [PathLink { link: 6..32, path: 12..13, line: None }]
        );
    }

    #[test]
    fn plain_path_scans_the_word_under_the_point() {
        let line = chars("at src/main.rs:10:5. a:b (x/y.rs) ....");
        assert_eq!(plain_path(&line, 5), Some(3..19));
        assert_eq!(plain_path(&line, 18), Some(3..19));
        assert_eq!(plain_path(&line, 19), None);
        assert_eq!(plain_path(&line, 2), None);
        // `a:b` splits into `a` and `:b`.
        assert_eq!(plain_path(&line, 21), Some(21..22));
        assert_eq!(plain_path(&line, 23), Some(22..24));
        assert_eq!(plain_path(&line, 25), None);
        assert_eq!(plain_path(&line, 27), Some(26..32));
        assert_eq!(plain_path(&line, 36), None);
    }

    #[test]
    fn path_body_ends_gives_the_longest_end_per_start() {
        assert_eq!(path_body_ends(&chars("ab.")), [2, 2, 0, 0, 0]);
        // `:1` stops a path, `:x` does not, and the `x` cannot start the rest of a body.
        assert_eq!(path_body_ends(&chars("a:1")), [1, 0, 3, 0, 0]);
        assert_eq!(path_body_ends(&chars("a:xb")), [4, 4, 4, 4, 0, 0]);
        assert_eq!(path_body_ends(&chars("(")), [0, 0, 0]);
        assert_eq!(path_body_ends(&[]), [0, 0]);
    }

    #[test]
    fn path_end_applies_first_char_rules_and_the_suffix() {
        let end = |text: &str, start: usize| {
            let word = chars(text);
            path_end(&word, &path_body_ends(&word), start)
        };
        assert_eq!(end("src/a.rs:3:4:", 0), Some(12));
        assert_eq!(end("a.rs(3,4).", 0), Some(9));
        assert_eq!(end("x", 0), Some(1));
        assert_eq!(end("x:7", 0), Some(3));
        // An opening delimiter or box drawing char starts no path, punctuation only a longer one.
        assert_eq!(end("(ab", 0), None);
        assert_eq!(end("─ab", 0), None);
        assert_eq!(end(".a", 0), Some(2));
        assert_eq!(end(".", 0), None);
        assert_eq!(end("a.", 1), None);
    }

    #[test]
    fn position_suffix_len_reads_colon_and_paren_forms() {
        let len = |text: &str| position_suffix_len(&chars(text));
        assert_eq!(len(":12"), 3);
        assert_eq!(len(":12:5:"), 5);
        assert_eq!(len("::12:x"), 4);
        assert_eq!(len("(12)"), 4);
        assert_eq!(len(":(12,5)"), 7);
        assert_eq!(len("(12:5)x"), 6);
        for none in ["", ":", ":x", "(12", "(12,)", "()", "::(12)", "(1,2,3)", "x:1"] {
            assert_eq!(len(none), 0, "{none:?}");
        }
    }

    #[test]
    fn digits_counts_leading_ascii_digits() {
        assert_eq!(digits(&chars("123a4")), 3);
        assert_eq!(digits(&chars("a1")), 0);
        assert_eq!(digits(&chars("١٢")), 0);
        assert_eq!(digits(&[]), 0);
    }

    #[test]
    fn first_unbalanced_open_paren_skips_balanced_pairs() {
        let first = |text: &str| first_unbalanced_open_paren(&chars(text));
        assert_eq!(first("Update(a/b.md"), Some(7));
        assert_eq!(first("file(copy).txt"), None);
        assert_eq!(first("a)b(c(d"), Some(4));
        assert_eq!(first("plain"), None);
    }
}
