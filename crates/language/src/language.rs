//! Languages and their registry; syntax comes from the in-tree lexer. A file is not assigned a
//! single language: one file can mix several (e.g. HTML), and the API reflects that.

use std::fmt;
use std::fmt::Debug;
use std::fmt::Formatter;
use std::hash::Hash;
use std::ops::Range;
use std::str;
use std::sync::Arc;

use async_trait::async_trait;
use exception::Exception;
use exception::exception;
use gpui::App;
use gpui::AsyncApp;
use gpui::Entity;
use lsp::LanguageServerBinary;
use lsp::LanguageServerId;
use lsp::LanguageServerName;
use lsp_types::CodeActionKind;
use lsp_types::InitializeParams;
use lsp_types::Uri;
use rustc_hash::FxHashMap;
use serde_json::Value;
use text::Anchor;

mod buffer;
mod char_classifier;
mod code_label;
mod definition;
mod diagnostic;
mod diagnostic_set;
mod file;
mod highlight_map;
mod language_config;
mod language_name;
mod language_registry;
pub mod language_settings;
mod lexer_tokens;
mod library;
mod lsp_adapter_delegate;
mod lsp_range;
mod manifest;
mod outline;
mod server_status;
mod task_context;
mod test_code;
mod text_diff;
mod worktree_id;

pub use buffer::AutoIndentExclusion;
pub use buffer::AutoindentMode;
pub use buffer::BracketMatch;
pub use buffer::Buffer;
pub use buffer::BufferChunks;
pub use buffer::BufferEvent;
pub use buffer::BufferRow;
pub use buffer::BufferSnapshot;
pub use buffer::Capability;
pub use buffer::Chunk;
pub use buffer::CursorShape;
pub use buffer::Diff;
pub use buffer::EditedBufferSnapshot;
pub use buffer::IndentKind;
pub use buffer::IndentSize;
pub use buffer::LanguageAwareStyling;
pub use buffer::WordsQuery;
pub use buffer::row_chunk;
pub use char_classifier::CharClassifier;
pub use char_classifier::CharKind;
pub use char_classifier::CharScopeContext;
pub use code_label::CodeLabel;
pub use code_label::Symbol;
pub use code_label::SymbolKind;
pub use definition::Language;
pub use definition::LanguageScope;
pub use definition::PLAIN_TEXT;
pub use diagnostic::Diagnostic;
pub use diagnostic::DiagnosticMessage;
pub use diagnostic::DiagnosticSourceKind;
pub use diagnostic::RelatedInformation;
pub use diagnostic::RelatedLocation;
pub use diagnostic_set::DiagnosticEntry;
pub use diagnostic_set::DiagnosticEntryRef;
pub use file::DiskState;
pub use file::File;
pub use file::LocalFile;
pub use highlight_map::HighlightId;
pub use highlight_map::highlight_id_for_name;
pub use language_config::BlockCommentConfig;
pub use language_config::BracketPair;
pub use language_config::LanguageConfig;
pub use language_config::LanguageMatcher;
pub use language_config::OrderedListConfig;
pub use language_config::TaskListConfig;
pub use language_config::WrapCharactersConfig;
pub use language_name::LanguageName;
pub use language_registry::LanguageRegistry;
pub use library::LibraryProvider;
pub use library::LibraryRoot;
pub use lsp_adapter_delegate::LspAdapterDelegate;
pub use lsp_range::point_from_lsp;
pub use lsp_range::point_to_lsp;
pub use lsp_range::range_from_lsp;
pub use lsp_range::range_to_lsp;
pub use manifest::ManifestDelegate;
pub use manifest::ManifestName;
pub use manifest::ManifestProvider;
pub use manifest::ManifestQuery;
pub use outline::Outline;
pub use outline::OutlineItem;
pub use outline::highlight_ranges_from_text;
pub use server_status::BinaryStatus;
pub use server_status::LanguageServerStatusUpdate;
pub use server_status::ServerHealth;
pub use task_context::ContextProvider;
pub use task_context::FoundRunnable;
pub use task_context::RunContext;
pub use test_code::is_test_path;
pub use text_diff::DiffOptions;
pub use text_diff::line_diff;
pub use text_diff::text_diff;
pub use text_diff::word_diff_ranges;
pub use worktree_id::WorktreeId;

pub use crate::language::diagnostic_set::DiagnosticSet;
pub use crate::language::language_settings::IndentGuideSettings;

#[expect(clippy::match_same_arms, reason = "lookup table, unknown kinds map to Null")]
pub const fn lsp_to_symbol_kind(kind: lsp_types::SymbolKind) -> SymbolKind {
    match kind {
        lsp_types::SymbolKind::FILE => SymbolKind::File,
        lsp_types::SymbolKind::MODULE => SymbolKind::Module,
        lsp_types::SymbolKind::NAMESPACE => SymbolKind::Namespace,
        lsp_types::SymbolKind::PACKAGE => SymbolKind::Package,
        lsp_types::SymbolKind::CLASS => SymbolKind::Class,
        lsp_types::SymbolKind::METHOD => SymbolKind::Method,
        lsp_types::SymbolKind::PROPERTY => SymbolKind::Property,
        lsp_types::SymbolKind::FIELD => SymbolKind::Field,
        lsp_types::SymbolKind::CONSTRUCTOR => SymbolKind::Constructor,
        lsp_types::SymbolKind::ENUM => SymbolKind::Enum,
        lsp_types::SymbolKind::INTERFACE => SymbolKind::Interface,
        lsp_types::SymbolKind::FUNCTION => SymbolKind::Function,
        lsp_types::SymbolKind::VARIABLE => SymbolKind::Variable,
        lsp_types::SymbolKind::CONSTANT => SymbolKind::Constant,
        lsp_types::SymbolKind::STRING => SymbolKind::String,
        lsp_types::SymbolKind::NUMBER => SymbolKind::Number,
        lsp_types::SymbolKind::BOOLEAN => SymbolKind::Boolean,
        lsp_types::SymbolKind::ARRAY => SymbolKind::Array,
        lsp_types::SymbolKind::OBJECT => SymbolKind::Object,
        lsp_types::SymbolKind::KEY => SymbolKind::Key,
        lsp_types::SymbolKind::NULL => SymbolKind::Null,
        lsp_types::SymbolKind::ENUM_MEMBER => SymbolKind::EnumMember,
        lsp_types::SymbolKind::STRUCT => SymbolKind::Struct,
        lsp_types::SymbolKind::EVENT => SymbolKind::Event,
        lsp_types::SymbolKind::OPERATOR => SymbolKind::Operator,
        lsp_types::SymbolKind::TYPE_PARAMETER => SymbolKind::TypeParameter,
        _ => SymbolKind::Null,
    }
}

/// Well-known UI actions servers embed in code lenses and actions, handled by the editor.
#[derive(Debug, Clone)]
pub enum ClientCommand {
    /// Open a location list (references panel / peek view).
    ShowLocations,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Location {
    pub buffer: Entity<Buffer>,
    pub range: Range<Anchor>,
}

/// Lets adapters intercept preference answers (like "Always" or "Never") and persist them.
#[derive(Debug, Clone)]
pub struct PromptResponseContext {
    /// The original message shown to the user.
    pub message: String,
    /// The action (button) the user selected.
    pub selected_action: lsp_types::MessageActionItem,
}

/// Calls the adapter's static methods once at startup and caches the results.
pub struct CachedLspAdapter {
    pub name: LanguageServerName,
    pub disk_based_diagnostic_sources: Vec<String>,
    pub disk_based_diagnostics_progress_token: Option<String>,
    language_ids: FxHashMap<LanguageName, String>,
    pub adapter: Arc<dyn LspAdapter>,
}

impl Debug for CachedLspAdapter {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("CachedLspAdapter")
            .field("name", &self.name)
            .field("disk_based_diagnostic_sources", &self.disk_based_diagnostic_sources)
            .field("disk_based_diagnostics_progress_token", &self.disk_based_diagnostics_progress_token)
            .field("language_ids", &self.language_ids)
            .finish_non_exhaustive()
    }
}

impl CachedLspAdapter {
    fn new(adapter: Arc<dyn LspAdapter>) -> Arc<Self> {
        let name = adapter.name();
        let disk_based_diagnostic_sources = adapter.disk_based_diagnostic_sources();
        let disk_based_diagnostics_progress_token = adapter.disk_based_diagnostics_progress_token();
        let language_ids = adapter.language_ids();

        Arc::new(CachedLspAdapter {
            name,
            disk_based_diagnostic_sources,
            disk_based_diagnostics_progress_token,
            language_ids,
            adapter,
        })
    }

    pub fn name(&self) -> LanguageServerName {
        self.adapter.name()
    }

    pub async fn find_binary(
        &self,
        delegate: &Arc<LspAdapterDelegate>,
        cx: &AsyncApp,
    ) -> Result<LanguageServerBinary, FindBinaryException> {
        self.adapter.find_binary(delegate, cx).await
    }

    pub fn code_action_kinds(&self) -> Option<Vec<CodeActionKind>> {
        self.adapter.code_action_kinds()
    }

    pub fn process_diagnostics(&self, params: &mut lsp_types::PublishDiagnosticsParams, server_id: LanguageServerId) {
        self.adapter.process_diagnostics(params, server_id);
    }

    pub fn diagnostic_message_to_markdown(&self, message: &str) -> Option<String> {
        self.adapter.diagnostic_message_to_markdown(message)
    }

    pub async fn process_completions(&self, completion_items: &mut [lsp_types::CompletionItem]) {
        self.adapter.process_completions(completion_items).await;
    }

    pub async fn labels_for_completions(
        &self,
        completion_items: &[lsp_types::CompletionItem],
        language: &Arc<Language>,
    ) -> Result<Vec<Option<CodeLabel>>, Exception> {
        Arc::clone(&self.adapter).labels_for_completions(completion_items, language).await
    }

    pub async fn labels_for_symbols(
        &self,
        symbols: &[Symbol],
        language: &Arc<Language>,
    ) -> Result<Vec<Option<CodeLabel>>, Exception> {
        Arc::clone(&self.adapter).labels_for_symbols(symbols, language).await
    }

    pub fn language_id(&self, language_name: &LanguageName) -> String {
        self.language_ids.get(language_name).cloned().unwrap_or_else(|| language_name.lsp_id())
    }

    pub fn process_prompt_response(&self, context: &PromptResponseContext, cx: &mut AsyncApp) {
        self.adapter.process_prompt_response(context, cx);
    }
}

/// Why [`LspAdapter::find_binary`] has no binary.
#[derive(Debug)]
pub enum FindBinaryException {
    /// Reported as `BinaryStatus::NotInstalled` instead of a failure.
    NotInstalled(Exception),
    Other(Exception),
}

impl From<FindBinaryException> for Exception {
    fn from(error: FindBinaryException) -> Self {
        match error {
            FindBinaryException::NotInstalled(exception) | FindBinaryException::Other(exception) => exception,
        }
    }
}

impl From<Exception> for FindBinaryException {
    fn from(exception: Exception) -> Self {
        Self::Other(exception)
    }
}

// async_trait marks its boxed futures `#[must_use]`
#[allow(clippy::double_must_use)]
#[async_trait(?Send)]
pub trait LspAdapter: 'static + Send + Sync {
    fn name(&self) -> LanguageServerName;

    /// Language servers are never installed by the editor, so `None` means unavailable.
    async fn check_if_user_installed(
        &self,
        _delegate: &Arc<LspAdapterDelegate>,
        _cx: &AsyncApp,
    ) -> Option<LanguageServerBinary> {
        None
    }

    /// The executable [`Self::check_if_user_installed`] looks for, named in the error
    /// when the server is not installed.
    fn binary_name(&self) -> String {
        self.name().0.to_string()
    }

    /// Finds the binary to start the server with. Adapters override this instead of
    /// [`Self::check_if_user_installed`] to explain why the server can't start.
    async fn find_binary(
        &self,
        delegate: &Arc<LspAdapterDelegate>,
        cx: &AsyncApp,
    ) -> Result<LanguageServerBinary, FindBinaryException> {
        self.check_if_user_installed(delegate, cx).await.ok_or_else(|| {
            FindBinaryException::NotInstalled(exception!(
                "language server {} is not installed: `{}` was not found on your PATH",
                self.name(),
                self.binary_name()
            ))
        })
    }

    fn process_diagnostics(&self, _: &mut lsp_types::PublishDiagnosticsParams, _: LanguageServerId) {}

    /// Post-processes completions provided by the language server.
    async fn process_completions(&self, _: &mut [lsp_types::CompletionItem]) {}

    fn diagnostic_message_to_markdown(&self, _message: &str) -> Option<String> {
        None
    }

    /// Fallback when the server finds no definition: the workspace symbol whose name ends with the
    /// returned label (its last space-separated part).
    fn definition_symbol_label(&self, _word: &str) -> Option<String> {
        None
    }

    async fn labels_for_completions(
        self: Arc<Self>,
        completions: &[lsp_types::CompletionItem],
        language: &Arc<Language>,
    ) -> Result<Vec<Option<CodeLabel>>, Exception> {
        let mut labels = Vec::new();
        for (ix, completion) in completions.iter().enumerate() {
            let label = self.label_for_completion(completion, language).await;
            if let Some(label) = label {
                labels.resize(ix + 1, None);
                *labels.last_mut().expect("labels were just pushed") = Some(label);
            }
        }
        Ok(labels)
    }

    async fn label_for_completion(&self, _: &lsp_types::CompletionItem, _: &Arc<Language>) -> Option<CodeLabel> {
        None
    }

    async fn labels_for_symbols(
        self: Arc<Self>,
        symbols: &[Symbol],
        language: &Arc<Language>,
    ) -> Result<Vec<Option<CodeLabel>>, Exception> {
        let mut labels = Vec::new();
        for (ix, symbol) in symbols.iter().enumerate() {
            let label = self.label_for_symbol(symbol, language).await;
            if let Some(label) = label {
                labels.resize(ix + 1, None);
                *labels.last_mut().expect("labels were just pushed") = Some(label);
            }
        }
        Ok(labels)
    }

    async fn label_for_symbol(&self, _symbol: &Symbol, _language: &Arc<Language>) -> Option<CodeLabel> {
        None
    }

    /// Sent as part of [`lsp_types::InitializeParams`].
    async fn initialization_options(
        self: Arc<Self>,
        _: &Arc<LspAdapterDelegate>,
        _cx: &mut AsyncApp,
    ) -> Result<Option<Value>, Exception> {
        Ok(None)
    }

    async fn workspace_configuration(
        self: Arc<Self>,
        _: &Arc<LspAdapterDelegate>,
        _: Option<Uri>,
        _cx: &mut AsyncApp,
    ) -> Result<Value, Exception> {
        Ok(serde_json::json!({}))
    }

    async fn additional_initialization_options(
        self: Arc<Self>,
        _target_language_server_id: LanguageServerName,
        _: &Arc<LspAdapterDelegate>,
    ) -> Result<Option<Value>, Exception> {
        Ok(None)
    }

    async fn additional_workspace_configuration(
        self: Arc<Self>,
        _target_language_server_id: LanguageServerName,
        _: &Arc<LspAdapterDelegate>,
        _cx: &mut AsyncApp,
    ) -> Result<Option<Value>, Exception> {
        Ok(None)
    }

    /// Returns a list of code actions supported by a given LspAdapter
    fn code_action_kinds(&self) -> Option<Vec<CodeActionKind>> {
        None
    }

    fn disk_based_diagnostic_sources(&self) -> Vec<String> {
        Vec::default()
    }

    fn disk_based_diagnostics_progress_token(&self) -> Option<String> {
        None
    }

    fn language_ids(&self) -> FxHashMap<LanguageName, String> {
        FxHashMap::default()
    }

    /// Support custom initialize params.
    fn prepare_initialize_params(&self, original: InitializeParams, _: &App) -> Result<InitializeParams, Exception> {
        Ok(original)
    }

    fn client_command(&self, _command_name: &str, _arguments: &[Value]) -> Option<ClientCommand> {
        None
    }

    /// Lets adapters intercept preference answers (like "Always" or "Never") to persist them.
    fn process_prompt_response(&self, _context: &PromptResponseContext, _cx: &mut AsyncApp) {}
}

pub trait CodeLabelExt {
    fn fallback_for_completion(item: &lsp_types::CompletionItem, language: Option<&Language>) -> CodeLabel;
}

impl CodeLabelExt for CodeLabel {
    fn fallback_for_completion(item: &lsp_types::CompletionItem, language: Option<&Language>) -> CodeLabel {
        let highlight_id = item.kind.and_then(|kind| {
            use lsp_types::CompletionItemKind as Kind;
            language?;
            match kind {
                Kind::CLASS | Kind::INTERFACE | Kind::STRUCT => highlight_id_for_name("type"),
                Kind::CONSTANT => highlight_id_for_name("constant"),
                Kind::CONSTRUCTOR => highlight_id_for_name("constructor"),
                Kind::ENUM => highlight_id_for_name("enum").or_else(|| highlight_id_for_name("type")),
                Kind::ENUM_MEMBER => highlight_id_for_name("variant").or_else(|| highlight_id_for_name("property")),
                Kind::FIELD | Kind::PROPERTY => highlight_id_for_name("property"),
                Kind::FUNCTION => highlight_id_for_name("function"),
                Kind::METHOD => highlight_id_for_name("function.method").or_else(|| highlight_id_for_name("function")),
                Kind::OPERATOR => highlight_id_for_name("operator"),
                Kind::VARIABLE => highlight_id_for_name("variable"),
                Kind::KEYWORD => highlight_id_for_name("keyword"),
                _ => None,
            }
        });

        let label = &item.label;
        let label_length = label.len();
        let runs = highlight_id.map_or_default(|highlight_id| vec![(0..label_length, highlight_id)]);
        let text = if let Some(detail) = item.detail.as_deref().filter(|detail| detail != label) {
            format!("{label} {detail}")
        } else if let Some(description) = item
            .label_details
            .as_ref()
            .and_then(|label_details| label_details.description.as_deref())
            .filter(|description| description != label)
        {
            format!("{label} {description}")
        } else {
            label.clone()
        };
        let filter_range = item
            .filter_text
            .as_deref()
            .and_then(|filter| text.find(filter).map(|ix| ix..ix + filter.len()))
            .unwrap_or(0..label_length);
        CodeLabel { text, runs, filter_range }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn find_binary_exception_converts_to_and_from_exception() {
        use exception::Exception;
        use exception::exception;

        use super::FindBinaryException;

        let not_installed = FindBinaryException::NotInstalled(exception!("missing"));
        assert_eq!(Exception::from(not_installed).message, "missing");
        assert!(matches!(FindBinaryException::from(exception!("failed")), FindBinaryException::Other(_)));
    }
}
