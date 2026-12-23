use std::fmt;
use std::fmt::Debug;
use std::fmt::Formatter;
use std::hash::Hash;
use std::hash::Hasher;
use std::mem;
use std::ops::Range;
use std::str;
use std::sync::Arc;
use std::sync::LazyLock;

use gpui::SharedString;
use rustc_hash::FxHashSet;

use crate::language::highlight_map::HighlightId;
use crate::language::language_config::BlockCommentConfig;
use crate::language::language_config::BracketPair;
use crate::language::language_config::BracketPairConfig;
use crate::language::language_config::LanguageConfig;
use crate::language::language_config::LanguageConfigOverride;
use crate::language::language_config::LanguageMatcher;
use crate::language::language_config::OrderedListConfig;
use crate::language::language_config::Override;
use crate::language::language_config::TaskListConfig;
use crate::language::language_name::LanguageId;
use crate::language::language_name::LanguageName;
use crate::language::lexer_tokens;
use crate::language::manifest::ManifestName;
use crate::language::task_context::ContextProvider;

/// A shared grammar for plain text, exposed for reuse by downstream crates.
pub static PLAIN_TEXT: LazyLock<Arc<Language>> = LazyLock::new(|| {
    Arc::new(Language::new(LanguageConfig {
        name: "Plain Text".into(),
        autoclose_before: ")]}".into(),
        matcher: (LanguageMatcher { path_suffixes: vec![SharedString::new_static("txt")], first_line_pattern: None })
            .into(),
        brackets: BracketPairConfig {
            pairs: vec![
                BracketPair { start: "(".to_owned(), end: ")".to_owned(), close: true, surround: true, newline: false },
                BracketPair { start: "[".to_owned(), end: "]".to_owned(), close: true, surround: true, newline: false },
                BracketPair { start: "{".to_owned(), end: "}".to_owned(), close: true, surround: true, newline: false },
                BracketPair {
                    start: "\"".to_owned(),
                    end: "\"".to_owned(),
                    close: true,
                    surround: true,
                    newline: false,
                },
                BracketPair { start: "'".to_owned(), end: "'".to_owned(), close: true, surround: true, newline: false },
            ],
            disabled_scopes_by_bracket_ix: Vec::default(),
        },
        ..Default::default()
    }))
});

/// Some languages (e.g. HTML) interleave others, so one buffer can contain nested scopes.
#[derive(Clone, Debug)]
pub struct LanguageScope {
    language: Arc<Language>,
    /// The scope the location is in that the language can configure: `string`, `comment` or `element`.
    override_name: Option<&'static str>,
}

pub struct Language {
    id: LanguageId,
    pub(crate) config: LanguageConfig,
    context_provider: Option<Arc<dyn ContextProvider>>,
    manifest_name: Option<ManifestName>,
}

impl Language {
    /// Each bracket's `not_in` scopes become the list of brackets its scope's override disables.
    pub(crate) fn new(mut config: LanguageConfig) -> Self {
        let disabled_scopes = mem::take(&mut config.brackets.disabled_scopes_by_bracket_ix);
        for (ix, scopes) in disabled_scopes.into_iter().enumerate() {
            for scope in scopes {
                config.overrides.entry(scope).or_default().disabled_bracket_ixs.push(ix as u16);
            }
        }
        Self { id: LanguageId::new(), config, context_provider: None, manifest_name: None }
    }

    pub(crate) fn with_context_provider(mut self, provider: Option<Arc<dyn ContextProvider>>) -> Self {
        self.context_provider = provider;
        self
    }

    pub(crate) fn with_manifest(mut self, name: Option<ManifestName>) -> Self {
        self.manifest_name = name;
        self
    }

    pub fn name(&self) -> LanguageName {
        self.config.name.clone()
    }
    pub const fn manifest(&self) -> Option<&ManifestName> {
        self.manifest_name.as_ref()
    }

    pub fn context_provider(&self) -> Option<Arc<dyn ContextProvider>> {
        self.context_provider.clone()
    }

    /// Whether a lexer grammar reads this language.
    pub fn has_grammar(&self) -> bool {
        lexer::grammar(self.config.name.as_ref()).is_some()
    }

    /// The highlights of `text` as this language's lexer grammar reads it on
    /// its own, within `range` and relative to its start.
    pub fn highlight_text(
        &self,
        text: &str,
        range: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, HighlightId)> + use<> {
        let grammar = lexer::grammar(self.config.name.as_ref());
        grammar.map_or_default(|grammar| lexer_tokens::highlight_text(grammar, text, range)).into_iter()
    }

    pub fn path_suffixes(&self) -> &[SharedString] {
        &self.config.matcher.path_suffixes
    }

    pub fn default_scope(self: &Arc<Self>) -> LanguageScope {
        LanguageScope { language: Arc::clone(self), override_name: None }
    }

    /// The first applying token's scope: a comment or markup text applies at its ends too, a
    /// string only strictly inside.
    pub(crate) fn class_scope(
        self: &Arc<Self>,
        classes: impl IntoIterator<Item = (lexer::Class, bool)>,
    ) -> LanguageScope {
        let override_name = classes.into_iter().find_map(|(class, inside)| match class {
            lexer::Class::Code => None,
            lexer::Class::String => inside.then_some("string"),
            lexer::Class::Comment => Some("comment"),
            lexer::Class::Text => self.config.overrides.contains_key("element").then_some("element"),
        });
        LanguageScope { language: Arc::clone(self), override_name }
    }

    pub fn snippet_scope_id(&self) -> String {
        self.config.name.snippet_scope_id()
    }

    pub const fn config(&self) -> &LanguageConfig {
        &self.config
    }
}

impl LanguageScope {
    pub fn path_suffixes(&self) -> &[SharedString] {
        self.language.path_suffixes()
    }

    /// Returns line prefix that is inserted in e.g. line continuations or
    /// in `toggle comments` action.
    pub fn line_comment_prefixes(&self) -> &[Arc<str>] {
        Override::as_option(self.config_override().map(|o| &o.line_comments), Some(&self.language.config.line_comments))
            .map_or([].as_slice(), |e| e.as_slice())
    }

    /// Config for block comments for this language.
    pub fn block_comment(&self) -> Option<&BlockCommentConfig> {
        Override::as_option(
            self.config_override().map(|o| &o.block_comment),
            self.language.config.block_comment.as_ref(),
        )
    }

    /// Config for documentation-style block comments for this language.
    pub fn documentation_comment(&self) -> Option<&BlockCommentConfig> {
        self.language.config.documentation_comment.as_ref()
    }

    /// Returns list markers that are inserted unchanged on newline (e.g., `- `, `* `, `+ `).
    pub fn unordered_list(&self) -> &[Arc<str>] {
        &self.language.config.unordered_list
    }

    /// Returns configuration for ordered lists with auto-incrementing numbers (e.g., `1. ` becomes `2. `).
    pub fn ordered_list(&self) -> &[OrderedListConfig] {
        &self.language.config.ordered_list
    }

    /// Returns configuration for task list continuation, if any (e.g., `- [x] ` continues as `- [ ] `).
    pub fn task_list(&self) -> Option<&TaskListConfig> {
        self.language.config.task_list.as_ref()
    }

    /// Extra word characters beyond alphanumerics and '_', for word motions and whole-word search.
    pub(crate) fn word_characters(&self) -> Option<&FxHashSet<char>> {
        Override::as_option(
            self.config_override().map(|o| &o.word_characters),
            Some(&self.language.config.word_characters),
        )
    }

    /// Returns a list of language-specific characters that are considered part of
    /// a completion query.
    pub(crate) fn completion_query_characters(&self) -> Option<&FxHashSet<char>> {
        Override::as_option(
            self.config_override().map(|o| &o.completion_query_characters),
            Some(&self.language.config.completion_query_characters),
        )
    }

    /// Returns a list of language-specific characters that are considered part of
    /// identifiers during linked editing operations.
    pub(crate) fn linked_edit_characters(&self) -> Option<&FxHashSet<char>> {
        Override::as_option(
            self.config_override().map(|o| &o.linked_edit_characters),
            Some(&self.language.config.linked_edit_characters),
        )
    }

    /// E.g. in a string or when renaming a function, insert just the name, not its signature.
    pub fn prefers_label_for_snippet_in_completion(&self) -> bool {
        self.config_override().and_then(|o| o.prefer_label_for_snippet).unwrap_or(false)
    }

    /// Returns a list of bracket pairs for a given language with an additional
    /// piece of information about whether the particular bracket pair is currently active for a given language.
    pub fn brackets(&self) -> impl Iterator<Item = (&BracketPair, bool)> {
        let mut disabled_ids = self.config_override().map_or(&[] as &[u16], |o| o.disabled_bracket_ixs.as_slice());
        self.language.config.brackets.pairs.iter().enumerate().map(move |(ix, bracket)| {
            let is_enabled = disabled_ids.first().is_none_or(|next_disabled_ix| ix != *next_disabled_ix as usize);
            if !is_enabled {
                disabled_ids = &disabled_ids[1..];
            }
            (bracket, is_enabled)
        })
    }

    pub fn should_autoclose_before(&self, c: char) -> bool {
        c.is_whitespace() || self.language.config.autoclose_before.contains(c)
    }

    pub const fn override_name(&self) -> Option<&str> {
        self.override_name
    }

    fn config_override(&self) -> Option<&LanguageConfigOverride> {
        self.language.config.overrides.get(self.override_name?)
    }
}

impl Hash for Language {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.id.eq(&other.id)
    }
}

impl Eq for Language {}

impl Debug for Language {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Language").field("name", &self.config.name).finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lexer::Class;

    use super::BracketPair;
    use super::BracketPairConfig;
    use super::Language;
    use super::LanguageConfig;
    use super::LanguageConfigOverride;
    use super::LanguageName;
    use crate::language::highlight_map::highlight_id_for_name;

    fn language(name: &str, quote_not_in: &[&str], overrides: &[&str]) -> Arc<Language> {
        let quote = BracketPair { start: "\"".into(), end: "\"".into(), close: true, surround: true, newline: false };
        Arc::new(Language::new(LanguageConfig {
            name: LanguageName::new(name),
            brackets: BracketPairConfig {
                pairs: vec![quote],
                disabled_scopes_by_bracket_ix: vec![quote_not_in.iter().map(|scope| (*scope).to_owned()).collect()],
            },
            overrides: overrides.iter().map(|name| ((*name).to_owned(), LanguageConfigOverride::default())).collect(),
            ..LanguageConfig::default()
        }))
    }

    #[test]
    fn class_scope_selects_the_override_that_disables_brackets() {
        let rust = language("Rust", &["string"], &[]);
        assert_eq!(rust.config().overrides["string"].disabled_bracket_ixs, [0]);
        let scope = |classes: &[(Class, bool)]| rust.class_scope(classes.iter().copied());
        let closes_quote = |classes: &[(Class, bool)]| scope(classes).brackets().any(|(_, enabled)| enabled);

        assert_eq!(scope(&[]).override_name(), None);
        assert_eq!(scope(&[(Class::Code, true)]).override_name(), None);
        // A string scope is exclusive of its ends, a comment scope inclusive.
        assert_eq!(scope(&[(Class::String, true)]).override_name(), Some("string"));
        assert_eq!(scope(&[(Class::String, false)]).override_name(), None);
        assert_eq!(scope(&[(Class::Comment, false)]).override_name(), Some("comment"));
        assert_eq!(scope(&[(Class::String, false), (Class::Comment, false)]).override_name(), Some("comment"));
        assert!(closes_quote(&[]));
        assert!(!closes_quote(&[(Class::String, true)]));
        assert!(closes_quote(&[(Class::Comment, true)]));

        // Markup text is a scope only for a language that configures `element`.
        assert_eq!(scope(&[(Class::Text, true)]).override_name(), None);
        let tsx = language("TSX", &[], &["element"]);
        assert_eq!(tsx.class_scope([(Class::Text, false)]).override_name(), Some("element"));
    }

    #[test]
    fn highlight_text_is_relative_to_the_range() {
        let rust = language("Rust", &[], &[]);
        assert!(rust.has_grammar());
        let keyword = highlight_id_for_name("keyword").unwrap();
        let source = "let a = fn_b();\nfn c() {}";
        let start = source.find("fn c").unwrap();
        let runs = rust.highlight_text(source, start..source.len()).collect::<Vec<_>>();
        assert_eq!(runs.first(), Some(&(0..2, keyword)));
        assert!(runs.iter().all(|(run, _)| run.end <= source.len() - start));

        let plain = language("No Such Language", &[], &[]);
        assert!(!plain.has_grammar());
        assert_eq!(plain.highlight_text(source, 0..source.len()).count(), 0);
        assert_eq!(highlight_id_for_name("no_such_capture"), None);
    }
}
