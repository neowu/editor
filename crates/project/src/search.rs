use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;
use std::sync::LazyLock;

use async_macos::yield_now;
use exception::Exception;
use gpui::Entity;
use language::Buffer;
use language::BufferSnapshot;
use path::PathMatcher;
use path::rel_path::RelPath;
use regex::Captures;
use regex::Regex;
use regex::RegexBuilder;
use text::Anchor;

#[derive(Debug)]
pub enum SearchResult {
    Buffer { buffer: Entity<Buffer>, ranges: Vec<Range<Anchor>> },
    LimitReached,
    WaitingForScan,
    Searching,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchInputKind {
    Query,
    Include,
    Exclude,
}

#[derive(Clone, Debug)]
pub struct SearchInputs {
    query: Arc<str>,
    files_to_include: PathMatcher,
    files_to_exclude: PathMatcher,
    match_full_paths: bool,
    buffers: Option<Vec<Entity<Buffer>>>,
}

impl SearchInputs {
    fn as_str(&self) -> &str {
        self.query.as_ref()
    }
    pub const fn files_to_include(&self) -> &PathMatcher {
        &self.files_to_include
    }
    pub const fn files_to_exclude(&self) -> &PathMatcher {
        &self.files_to_exclude
    }
}
#[derive(Clone, Debug)]
pub struct SearchQuery {
    regex: Regex,
    /// The query is plain text, escaped to build `regex`.
    literal: bool,
    replacement: Option<String>,
    /// `replacement` with escape sequences resolved; only set for regex queries.
    replacement_template: Option<String>,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
    inner: SearchInputs,
}

impl SearchQuery {
    /// With `match_full_paths`, include/exclude match paths starting with the project root name,
    /// otherwise worktree-relative paths.
    pub fn text(
        query: impl Into<String>,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<Buffer>>>,
    ) -> Result<Self, Exception> {
        let mut query: String = query.into();
        text::LineEnding::normalize(&mut query);
        let pattern = regex::escape(&query);
        let inner = SearchInputs { query: query.into(), files_to_include, files_to_exclude, match_full_paths, buffers };
        Self::build(pattern, true, whole_word, case_sensitive, include_ignored, inner)
    }

    /// With `match_full_paths`, include/exclude match paths starting with the project root name,
    /// otherwise worktree-relative paths.
    pub fn regex(
        query: impl Into<String>,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<Buffer>>>,
    ) -> Result<Self, Exception> {
        let query: String = query.into();
        let (case_sensitive, pattern) =
            Self::case_sensitive_from_pattern(&query).unwrap_or_else(|| (case_sensitive, query.clone()));
        let inner = SearchInputs { query: query.into(), files_to_include, files_to_exclude, match_full_paths, buffers };
        Self::build(pattern, false, whole_word, case_sensitive, include_ignored, inner)
    }

    fn build(
        mut pattern: String,
        literal: bool,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        inner: SearchInputs,
    ) -> Result<Self, Exception> {
        if whole_word && !literal && !pattern.is_empty() {
            // Checked before wrapping, which would pair up the parentheses in `a)|(b`.
            RegexBuilder::new(&pattern).build()?;
            pattern = format!(r"\b{{start-half}}(?:{pattern})\b{{end-half}}");
        } else if whole_word {
            let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
            let start = if pattern.starts_with(is_word_char) { r"\b" } else { "" };
            let end = if pattern.ends_with(is_word_char) { r"\b" } else { "" };
            pattern = format!("{start}{pattern}{end}");
        }
        let regex =
            RegexBuilder::new(&pattern).case_insensitive(!case_sensitive).multi_line(true).crlf(true).build()?;
        Ok(Self {
            regex,
            literal,
            replacement: None,
            replacement_template: None,
            whole_word,
            case_sensitive,
            include_ignored,
            inner,
        })
    }

    /// Strips `\c` (insensitive) / `\C` (sensitive) modifiers; `None` if there are none.
    fn case_sensitive_from_pattern(query: &str) -> Option<(bool, String)> {
        if !(query.contains("\\c") || query.contains("\\C")) {
            return None;
        }

        let mut was_escaped = false;
        let mut new_query = String::new();
        let mut is_case_sensitive = None;

        for c in query.chars() {
            if was_escaped {
                if c == 'c' {
                    is_case_sensitive = Some(false);
                } else if c == 'C' {
                    is_case_sensitive = Some(true);
                } else {
                    new_query.push('\\');
                    new_query.push(c);
                }
                was_escaped = false;
            } else if c == '\\' {
                was_escaped = true;
            } else {
                new_query.push(c);
            }
        }
        if was_escaped {
            new_query.push('\\');
        }

        is_case_sensitive.map(|c| (c, new_query))
    }

    pub fn with_replacement(mut self, new_replacement: String) -> Self {
        // Prepared here rather than in `replacement_for`, which runs for every hit.
        self.replacement_template = (!self.literal).then(|| unescape_replacement(&new_replacement));
        self.replacement = Some(new_replacement);
        self
    }

    pub(crate) fn is_match(&self, text: &str) -> bool {
        !self.is_empty() && self.regex.is_match(text)
    }

    /// Returns the replacement text for this `SearchQuery`.
    pub fn replacement(&self) -> Option<&str> {
        self.replacement.as_deref()
    }

    /// Expands `hit` against its line so anchors and word boundaries retain context.
    pub fn replacement_for<'a>(&self, line: &'a str, hit: Range<usize>) -> Option<Cow<'a, str>> {
        let Some(template) = &self.replacement_template else {
            return self.replacement.clone().map(Cow::from);
        };
        let captures = self
            .regex
            .captures_at(line, hit.start)
            .filter(|captures| captures.get(0).is_some_and(|m| m.range() == hit));
        let Some(captures) = captures else {
            // The pattern may not match the whole line (e.g. a selection starting mid-line), so match the hit
            // alone.
            return Some(self.regex.replace(line.get(hit)?, template.as_str()));
        };
        let mut replaced = String::new();
        captures.expand(template, &mut replaced);
        Some(Cow::Owned(replaced))
    }

    /// Matches in `buffer` (or its `subrange`), stopping after `max_matches`.
    pub async fn search(
        &self,
        buffer: &BufferSnapshot,
        subrange: Option<Range<usize>>,
        max_matches: usize,
    ) -> Vec<Range<usize>> {
        const YIELD_INTERVAL: usize = 20000;

        if self.is_empty() || max_matches == 0 {
            return Vec::default();
        }
        let text = match subrange {
            Some(range) => buffer.as_rope().slice(range).to_string(),
            None => buffer.as_rope().to_string(),
        };
        let mut matches = Vec::new();
        for (ix, mat) in self.regex.find_iter(&text).take(max_matches).enumerate() {
            if (ix + 1) % YIELD_INTERVAL == 0 {
                yield_now().await;
            }
            matches.push(mat.range());
        }
        matches
    }

    /// Whether there is nothing to search for, as in a regex query with only a case modifier.
    pub fn is_empty(&self) -> bool {
        self.regex.as_str().is_empty()
    }

    pub fn as_str(&self) -> &str {
        self.as_inner().as_str()
    }

    pub const fn whole_word(&self) -> bool {
        self.whole_word
    }

    pub const fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    pub const fn include_ignored(&self) -> bool {
        self.include_ignored
    }

    pub const fn is_regex(&self) -> bool {
        !self.literal
    }

    pub const fn replacement_requires_context(&self) -> bool {
        !self.literal
    }

    pub(crate) const fn files_to_include(&self) -> &PathMatcher {
        self.as_inner().files_to_include()
    }

    pub(crate) const fn files_to_exclude(&self) -> &PathMatcher {
        self.as_inner().files_to_exclude()
    }

    pub(crate) const fn buffers(&self) -> Option<&Vec<Entity<Buffer>>> {
        self.as_inner().buffers.as_ref()
    }

    pub(crate) const fn is_opened_only(&self) -> bool {
        self.as_inner().buffers.is_some()
    }

    pub(crate) fn filters_path(&self) -> bool {
        !(self.files_to_exclude().sources().next().is_none() && self.files_to_include().sources().next().is_none())
    }

    pub(crate) const fn match_full_paths(&self) -> bool {
        self.as_inner().match_full_paths
    }

    /// Check match full paths to determine whether you're required to pass a fully qualified
    /// project path (starts with a project root).
    pub(crate) fn match_path(&self, file_path: &RelPath) -> bool {
        let mut path = file_path.to_rel_path_buf();
        loop {
            if self.files_to_exclude().is_match(&path) {
                return false;
            } else if self.files_to_include().sources().next().is_none() || self.files_to_include().is_match(&path) {
                return true;
            } else if !path.pop() {
                return false;
            }
        }
    }
    pub const fn as_inner(&self) -> &SearchInputs {
        &self.inner
    }

    pub fn search_str(&self, text: &str) -> Vec<Range<usize>> {
        if self.is_empty() {
            return Vec::new();
        }

        self.regex.find_iter(text).map(|mat| mat.range()).collect()
    }
}

/// Resolves the escape sequences supported in replacements, leaving capture references as is.
fn unescape_replacement(replacement: &str) -> String {
    static ESCAPES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\\\|\\n|\\t").expect("static regex is valid"));
    ESCAPES
        .replace_all(replacement, |captures: &Captures| match &captures[0] {
            r"\\" => "\\",
            r"\n" => "\n",
            _ => "\t",
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use exception::Exception;
    use path::PathMatcher;

    use super::SearchQuery;

    fn regex_query(pattern: &str, replacement: &str) -> SearchQuery {
        SearchQuery::regex(pattern, false, true, false, PathMatcher::default(), PathMatcher::default(), false, None)
            .expect("valid regex")
            .with_replacement(replacement.to_owned())
    }

    fn replace_first_hit(pattern: &str, replacement: &str, line: &str) -> Option<String> {
        let query = regex_query(pattern, replacement);
        let hit = query.search_str(line).into_iter().next()?;
        query.replacement_for(line, hit).map(std::borrow::Cow::into_owned)
    }

    #[test]
    fn replacement_for_capture_reference_followed_by_non_ascii_text() {
        assert_eq!(replace_first_hit(r"(\d+)e", "$1ème", "2e étage").as_deref(), Some("2ème"));
        assert_eq!(replace_first_hit(r"(\d+)e", "${1}ème", "2e étage").as_deref(), Some("2ème"));
        assert_eq!(replace_first_hit(r"(?<number>\d+)e", "$numberème", "2e étage").as_deref(), Some("2ème"));
        assert_eq!(replace_first_hit(r"第(\d+)回", "第$1章", "第12回").as_deref(), Some("第12章"));
        // A non-ASCII group name needs braces.
        assert_eq!(replace_first_hit(r"(?<né>\d+)e", "${né}!", "2e").as_deref(), Some("2!"));
        // ASCII-only references and escaped dollars are untouched.
        assert_eq!(replace_first_hit(r"(\d+)e", "$1x $$1", "2e").as_deref(), Some(" $1"));
    }

    #[test]
    fn replacement_for_capture_reference_when_hit_does_not_match_in_line() {
        // The word boundary keeps the pattern from matching at the hit within the line, which
        // exercises the fallback that matches the hit on its own.
        let query = regex_query(r"\b(\d+)e", "$1ème");
        let line = "x2e";
        assert_eq!(query.replacement_for(line, 1..line.len()).as_deref(), Some("2ème"));
    }

    #[test]
    fn with_replacement_prepares_the_replacement_again() {
        let query = regex_query(r"(\d+)e", "$1ème");
        assert_eq!(query.replacement(), Some("$1ème"));
        assert_eq!(query.replacement_for("2e", 0..2).as_deref(), Some("2ème"));

        let query = query.with_replacement(r"$1è\t".to_owned());
        assert_eq!(query.replacement(), Some(r"$1è\t"));
        assert_eq!(query.replacement_for("2e", 0..2).as_deref(), Some("2è\t"));
    }

    #[test]
    fn is_match_finds_nothing_for_an_empty_query() {
        assert!(regex_query("ne+dle", "").is_match("hay needle"));
        assert!(!regex_query("ne+dle", "").is_match("hay"));
        assert!(!regex_query("", "").is_match("hay"));
    }

    fn text_hits(query: &str, whole_word: bool, case_sensitive: bool, text: &str) -> Vec<String> {
        let paths = PathMatcher::default;
        SearchQuery::text(query, whole_word, case_sensitive, false, paths(), paths(), false, None)
            .expect("text is always a valid query")
            .search_str(text)
            .into_iter()
            .map(|range| text[range].to_owned())
            .collect()
    }

    #[test]
    fn text_query_matches_regex_syntax_literally() {
        assert_eq!(text_hits("a.b(c)*", false, true, "a.b(c)* axb(c)"), ["a.b(c)*"]);
        assert_eq!(text_hits(r"\c", false, true, r"\c \C c"), [r"\c"]);
        assert_eq!(text_hits("a\r\nb", false, true, "a\nb"), ["a\nb"]);
        let long = "é(x".repeat(4_000);
        assert_eq!(text_hits(&long, false, false, &long), [long.as_str()]);
    }

    #[test]
    fn text_query_ignores_case_beyond_ascii() {
        assert_eq!(text_hits("été", false, false, "Été été ÉTÉ"), ["Été", "été", "ÉTÉ"]);
        assert_eq!(text_hits("été", false, true, "Été été ÉTÉ"), ["été"]);
    }

    #[test]
    fn whole_word_bounds_only_the_ends_that_are_word_characters() {
        assert_eq!(text_hits("self", true, true, "self myself self_ (self)").len(), 2);
        assert_eq!(text_hits("été", true, true, "été étés").len(), 1);
        assert_eq!(text_hits(".len", true, true, "a.len b.length").len(), 1);
        assert_eq!(text_hits("f(", true, true, "f(x) of(x)").len(), 1);
    }

    fn whole_word_regex(pattern: &str) -> Result<SearchQuery, Exception> {
        let paths = PathMatcher::default;
        SearchQuery::regex(pattern, true, true, false, paths(), paths(), false, None)
    }

    #[test]
    fn whole_word_bounds_the_complete_regex() {
        let hit_starts = |pattern: &str, text: &str| {
            let hits = whole_word_regex(pattern).expect("valid regex").search_str(text);
            hits.into_iter().map(|hit| hit.start).collect::<Vec<_>>()
        };
        assert_eq!(hit_starts("foo|bar", "foobar foo bar"), [7, 11]);
        assert_eq!(hit_starts("(foo)", "food foo"), [5]);
        assert_eq!(hit_starts(r"\d+", "x12y 12"), [5]);
        // An end that is not a word character only needs no word character next to it.
        assert_eq!(hit_starts(r"foo\(", "foo( xfoo("), [0]);
        assert_eq!(hit_starts(r"FOO\c", "food foo"), [5]);
    }

    #[test]
    fn whole_word_keeps_capture_numbers_and_rejects_unbalanced_groups() {
        let query = whole_word_regex("(a)|(b)").expect("valid regex").with_replacement("[$1][$2]".to_owned());
        assert_eq!(query.replacement_for("ab b", 3..4).as_deref(), Some("[][b]"));
        whole_word_regex("a)|(b").unwrap_err();
    }

    #[test]
    fn case_modifier_alone_is_an_empty_query() {
        for query in [regex_query(r"\c", ""), whole_word_regex(r"\C").expect("valid regex")] {
            assert!(query.is_empty());
            assert!(query.search_str("abc").is_empty());
        }
        assert!(!regex_query(r"a\c", "").is_empty());
    }

    #[test]
    fn case_modifier_keeps_an_incomplete_escape() {
        assert_eq!(SearchQuery::case_sensitive_from_pattern(r"foo\c\"), Some((false, r"foo\".to_owned())));
        assert_eq!(SearchQuery::case_sensitive_from_pattern(r"foo\\\C"), Some((true, r"foo\\".to_owned())));
        let paths = PathMatcher::default;
        SearchQuery::regex(r"foo\c\", false, true, false, paths(), paths(), false, None).unwrap_err();
    }

    #[test]
    fn regex_query_reads_the_case_modifier_and_rejects_lookaround() {
        assert_eq!(regex_query(r"ab\c", "").search_str("ab AB"), [0..2, 3..5]);
        let paths = PathMatcher::default;
        SearchQuery::regex("a(?=b)", false, true, false, paths(), paths(), false, None).unwrap_err();
    }
}
