use std::sync::Arc;

use language::ContextProvider;
use language::LanguageConfig;
use language::LspAdapter;
use language::ManifestName;
use language::language_settings::LanguageSettings;

/// Everything that defines a language; each language module builds its own.
pub(crate) struct LanguageDef {
    /// Source of the language's `config/{lang}.toml`, via `include_str!`.
    pub(crate) config: &'static str,
    /// Language servers in start order; the first is the primary server.
    pub(crate) adapters: Vec<Arc<dyn LspAdapter>>,
    pub(crate) context: Option<Arc<dyn ContextProvider>>,
    pub(crate) manifest_name: Option<ManifestName>,
    pub(crate) settings: LanguageSettings,
    /// File globs that select the language before path suffixes do.
    pub(crate) file_types: &'static [&'static str],
}

impl LanguageDef {
    /// A language with no servers or tasks.
    pub(crate) const fn new(config: &'static str, settings: LanguageSettings) -> Self {
        Self { config, adapters: Vec::new(), context: None, manifest_name: None, settings, file_types: &[] }
    }

    pub(crate) fn parse_config(&self) -> LanguageConfig {
        LanguageConfig::from_toml(self.config).unwrap_or_else(|error| panic!("invalid language config: {error:#}"))
    }
}
