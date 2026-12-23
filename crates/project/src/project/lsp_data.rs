use std::borrow::Cow;
use std::fmt;
use std::fmt::Debug;
use std::fmt::Formatter;
use std::hash::Hash;
use std::hash::Hasher;
use std::ops::Range;
use std::path::Path;
use std::str;
use std::sync::Arc;

use gpui::App;
use gpui::Hsla;
use gpui::SharedString;
use gpui::Window;
use language::CodeLabel;
use language::Language;
use language::Location;
use language::WorktreeId;
use language::language_settings::InlayHintKind;
use lsp::LanguageServerId;
use lsp::LanguageServerName;
use lsp_types::CodeActionKind;
use lsp_types::CompletionItemKind;
use lsp_types::DocumentHighlightKind;
use lsp_types::InsertTextMode;
use rope::PointUtf16;
use rope::Rope;
use rope::Unclipped;
use text::Anchor;

use crate::project::color_extractor;
use crate::project::project_path::ProjectPath;

#[derive(Debug, Default)]
pub enum PrepareRenameResponse {
    Success {
        range: Range<Anchor>,
        language_server_id: Option<LanguageServerId>,
    },
    OnlyUnpreparedRenameSupported,
    #[default]
    InvalidPosition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InlayId {
    Hint(usize),
    Color(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlayHint {
    pub position: Anchor,
    pub label: InlayHintLabel,
    pub kind: Option<InlayHintKind>,
    pub padding_left: bool,
    pub padding_right: bool,
    pub tooltip: Option<InlayHintTooltip>,
    pub text_edits: Option<InlayHintTextEdits>,
    pub resolve_state: ResolveState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlayHintTextEdits {
    pub edits: Vec<(Range<Anchor>, String)>,
    pub buffer_version: clock::Global,
}

/// The user's intent behind a given completion confirmation.
#[derive(PartialEq, Eq, Hash, Debug, Clone, Copy)]
pub enum CompletionIntent {
    /// Commit the result, running side effects; LSP completions respect `completions.lsp_insert_mode`.
    Complete,
    /// Similar to [Self::Complete], but behaves like `lsp_insert_mode` is set to `insert`.
    CompleteWithInsert,
    /// Similar to [Self::Complete], but behaves like `lsp_insert_mode` is set to `replace`.
    CompleteWithReplace,
    /// Keep composing: no side effects.
    Compose,
}

/// A group change between consecutive items inserts a divider; a label adds a non-selectable header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionGroup {
    /// Identity of this group, used to detect transitions between consecutive items.
    key: SharedString,
    /// When set, a non-selectable header with this text is rendered below the divider.
    pub label: Option<SharedString>,
}

/// Similar to `CoreCompletion`, but with extra metadata attached.
#[derive(Clone)]
pub struct Completion {
    /// The range of text that will be replaced by this completion.
    pub replace_range: Range<Anchor>,
    /// The new text that will be inserted.
    pub new_text: String,
    /// A label for this completion that is shown in the menu.
    pub label: CodeLabel,
    /// The documentation for this completion.
    pub documentation: Option<CompletionDocumentation>,
    /// Completion data source which it was constructed from.
    pub source: CompletionSource,
    /// Filter query runs from here to the cursor; `None` means the start of the surrounding word.
    pub match_start: Option<Anchor>,
    /// Key used for de-duplicating snippets. If None, always considered unique.
    pub snippet_deduplication_key: Option<(usize, usize)>,
    /// Whether to adjust indentation (the default) or not.
    pub insert_text_mode: Option<InsertTextMode>,
    /// Returns whether to retrigger completions after confirming; otherwise the completion is committed.
    pub confirm: Option<Arc<dyn Send + Sync + Fn(CompletionIntent, &mut Window, &mut App) -> bool>>,
    /// See [`CompletionGroup`].
    pub group: Option<CompletionGroup>,
}

#[derive(Debug, Clone)]
pub enum CompletionSource {
    Lsp {
        /// The alternate `insert` range, if provided by the LSP server.
        insert_range: Option<Range<Anchor>>,
        /// The id of the language server that produced this completion.
        server_id: LanguageServerId,
        /// The raw completion provided by the language server.
        lsp_completion: Box<lsp_types::CompletionItem>,
        /// A set of defaults for this completion item.
        lsp_defaults: Option<Arc<lsp_types::CompletionListItemDefaults>>,
        /// Whether this completion has been resolved, to ensure it happens once per completion.
        resolved: bool,
    },
    Custom,
    BufferWord {
        word_range: Range<Anchor>,
        resolved: bool,
    },
}

impl CompletionSource {
    pub(crate) const fn server_id(&self) -> Option<LanguageServerId> {
        if let CompletionSource::Lsp { server_id, .. } = self { Some(*server_id) } else { None }
    }

    fn filter_text(&self) -> Option<&str> {
        if let Self::Lsp { lsp_completion, .. } = self {
            Some(lsp_completion.filter_text.as_deref().unwrap_or(lsp_completion.label.as_str()))
        } else {
            None
        }
    }

    pub fn lsp_completion(&self, apply_defaults: bool) -> Option<Cow<'_, lsp_types::CompletionItem>> {
        let Self::Lsp { lsp_completion, lsp_defaults, .. } = self else {
            return None;
        };
        let Some(lsp_defaults) = lsp_defaults.as_ref().filter(|_| apply_defaults) else {
            return Some(Cow::Borrowed(lsp_completion));
        };
        let mut completion_with_defaults = *lsp_completion.clone();
        let default_commit_characters = lsp_defaults.commit_characters.as_ref();
        let default_edit_range = lsp_defaults.edit_range.as_ref();
        let default_insert_text_format = lsp_defaults.insert_text_format.as_ref();
        let default_insert_text_mode = lsp_defaults.insert_text_mode.as_ref();

        if default_commit_characters.is_some()
            || default_edit_range.is_some()
            || default_insert_text_format.is_some()
            || default_insert_text_mode.is_some()
        {
            if completion_with_defaults.commit_characters.is_none() && default_commit_characters.is_some() {
                completion_with_defaults.commit_characters = default_commit_characters.cloned();
            }
            if completion_with_defaults.text_edit.is_none() {
                match default_edit_range {
                    Some(lsp_types::CompletionListItemDefaultsEditRange::Range(range)) => {
                        completion_with_defaults.text_edit =
                            Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
                                range: *range,
                                new_text: completion_with_defaults.label.clone(),
                            }));
                    }
                    Some(lsp_types::CompletionListItemDefaultsEditRange::InsertAndReplace { insert, replace }) => {
                        completion_with_defaults.text_edit =
                            Some(lsp_types::CompletionTextEdit::InsertAndReplace(lsp_types::InsertReplaceEdit {
                                new_text: completion_with_defaults.label.clone(),
                                insert: *insert,
                                replace: *replace,
                            }));
                    }
                    None => {}
                }
            }
            if completion_with_defaults.insert_text_format.is_none() && default_insert_text_format.is_some() {
                completion_with_defaults.insert_text_format = default_insert_text_format.copied();
            }
            if completion_with_defaults.insert_text_mode.is_none() && default_insert_text_mode.is_some() {
                completion_with_defaults.insert_text_mode = default_insert_text_mode.copied();
            }
        }
        Some(Cow::Owned(completion_with_defaults))
    }
}

impl Debug for Completion {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Completion")
            .field("replace_range", &self.replace_range)
            .field("new_text", &self.new_text)
            .field("label", &self.label)
            .field("documentation", &self.documentation)
            .field("source", &self.source)
            .finish()
    }
}

/// Response from a source of completions.
pub struct CompletionResponse {
    pub completions: Vec<Completion>,
    pub display_options: CompletionDisplayOptions,
    /// When false, indicates that the list is complete and does not need to be re-queried if it
    /// can be filtered instead.
    pub is_incomplete: bool,
}

#[derive(Default)]
pub struct CompletionDisplayOptions {
    pub dynamic_width: bool,
}

impl CompletionDisplayOptions {
    pub const fn merge(&mut self, other: &CompletionDisplayOptions) {
        self.dynamic_width = self.dynamic_width && other.dynamic_width;
    }
}

/// Response from language server completion request.
#[derive(Clone, Debug, Default)]
pub(crate) struct CoreCompletionResponse {
    pub(crate) completions: Vec<CoreCompletion>,
    /// When false, indicates that the list is complete and does not need to be re-queried if it
    /// can be filtered instead.
    pub(crate) is_incomplete: bool,
}

/// A generic completion that can come from different sources.
#[derive(Clone, Debug)]
pub(crate) struct CoreCompletion {
    pub(crate) replace_range: Range<Anchor>,
    pub(crate) new_text: String,
    pub(crate) source: CompletionSource,
}

/// A code action provided by a language server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeAction {
    /// The id of the language server that produced this code action.
    pub server_id: LanguageServerId,
    /// The range of the buffer where this code action is applicable.
    pub range: Range<Anchor>,
    /// The raw code action provided by the language server.
    /// Can be either an action or a command.
    pub lsp_action: LspAction,
    /// Whether the action needs to be resolved using the language server.
    pub resolved: bool,
}

/// An action sent back by a language server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LspAction {
    /// An action with the full data, may have a command or may not.
    /// May require resolving.
    Action(Box<lsp_types::CodeAction>),
    /// A command data to run as an action.
    Command(lsp_types::Command),
    /// A code lens data to run as an action.
    CodeLens(lsp_types::CodeLens),
}

impl LspAction {
    pub fn title(&self) -> &str {
        match self {
            Self::Action(action) => &action.title,
            Self::Command(command) => &command.title,
            Self::CodeLens(lens) => lens.command.as_ref().map_or("Unknown command", |command| command.title.as_str()),
        }
    }

    pub(crate) fn action_kind(&self) -> Option<CodeActionKind> {
        match self {
            Self::Action(action) => action.kind.clone(),
            Self::Command(_) => Some(CodeActionKind::new("command")),
            Self::CodeLens(_) => Some(CodeActionKind::new("code lens")),
        }
    }

    pub(crate) fn edit(&self) -> Option<&lsp_types::WorkspaceEdit> {
        match self {
            Self::Action(action) => action.edit.as_ref(),
            Self::Command(_) | Self::CodeLens(_) => None,
        }
    }

    pub fn command(&self) -> Option<&lsp_types::Command> {
        match self {
            Self::Action(action) => action.command.as_ref(),
            Self::Command(command) => Some(command),
            Self::CodeLens(lens) => lens.command.as_ref(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveState {
    Resolved,
    CanResolve(LanguageServerId, Option<lsp_types::LSPAny>),
    Resolving,
}

impl InlayHint {
    pub fn text(&self) -> Rope {
        match &self.label {
            InlayHintLabel::String(s) => Rope::from(s),
            InlayHintLabel::LabelParts(parts) => parts.iter().map(|part| &*part.value).collect(),
        }
    }

    pub fn has_text_edits(&self) -> bool {
        self.text_edits.as_ref().is_some_and(|text_edits| !text_edits.edits.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlayHintLabel {
    String(String),
    LabelParts(Vec<InlayHintLabelPart>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlayHintLabelPart {
    pub value: String,
    pub tooltip: Option<InlayHintLabelPartTooltip>,
    pub location: Option<(LanguageServerId, lsp_types::Location)>,
    pub command: Option<(LanguageServerId, lsp_types::Command)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlayHintTooltip {
    String(String),
    MarkupContent(MarkupContent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlayHintLabelPartTooltip {
    String(String),
    MarkupContent(MarkupContent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkupContent {
    pub kind: HoverBlockKind,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationLink {
    pub origin: Option<Location>,
    pub target: Location,
}

#[derive(Debug)]
pub struct DocumentHighlight {
    pub range: Range<Anchor>,
    pub kind: DocumentHighlightKind,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub(crate) language_server_name: LanguageServerName,
    pub(crate) source_worktree_id: WorktreeId,
    pub(crate) source_language_server_id: LanguageServerId,
    pub path: SymbolLocation,
    pub label: CodeLabel,
    pub name: String,
    pub range: Range<Unclipped<PointUtf16>>,
}

#[derive(Clone, Debug)]
pub(crate) struct DocumentSymbol {
    pub(crate) name: String,
    pub(crate) range: Range<Unclipped<PointUtf16>>,
    pub(crate) selection_range: Range<Unclipped<PointUtf16>>,
    pub(crate) children: Vec<DocumentSymbol>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverBlock {
    pub text: String,
    pub kind: HoverBlockKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoverBlockKind {
    PlainText,
    Markdown,
    Code { language: String },
}

#[derive(Debug, Clone)]
pub struct Hover {
    pub contents: Vec<HoverBlock>,
    pub range: Option<Range<Anchor>>,
    pub language: Option<Arc<Language>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocumentColor {
    pub lsp_range: lsp_types::Range,
    pub color: lsp_types::Color,
    pub(crate) resolved: bool,
    pub(crate) color_presentations: Vec<ColorPresentation>,
}

impl Eq for DocumentColor {}

impl Hash for DocumentColor {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.lsp_range.hash(state);
        gpui::canonical_float_bits(self.color.red).hash(state);
        gpui::canonical_float_bits(self.color.green).hash(state);
        gpui::canonical_float_bits(self.color.blue).hash(state);
        gpui::canonical_float_bits(self.color.alpha).hash(state);
        self.resolved.hash(state);
        self.color_presentations.hash(state);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColorPresentation {
    label: SharedString,
    text_edit: Option<lsp_types::TextEdit>,
    additional_text_edits: Vec<lsp_types::TextEdit>,
}

impl Hash for ColorPresentation {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.label.hash(state);
        if let Some(ref edit) = self.text_edit {
            edit.range.hash(state);
            edit.new_text.hash(state);
        }
        self.additional_text_edits.len().hash(state);
        for edit in &self.additional_text_edits {
            edit.range.hash(state);
            edit.new_text.hash(state);
        }
    }
}

/// An LSP diagnostics associated with a certain language server.
#[derive(Clone, Debug, Default)]
pub(crate) enum LspPullDiagnostics {
    #[default]
    Default,
    Response {
        /// The id of the language server that produced diagnostics.
        server_id: LanguageServerId,
        /// URI of the resource,.
        uri: lsp_types::Uri,
        /// The ID provided by the dynamic registration that produced diagnostics.
        registration_id: Option<SharedString>,
        /// The diagnostics produced by this language server.
        diagnostics: PulledDiagnostics,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum PulledDiagnostics {
    Unchanged {
        /// An ID the current pulled batch for this file.
        /// If given, can be used to query workspace diagnostics partially.
        result_id: SharedString,
    },
    Changed {
        result_id: Option<SharedString>,
        diagnostics: Vec<lsp_types::Diagnostic>,
    },
}

impl Completion {
    pub fn kind(&self) -> Option<CompletionItemKind> {
        let lsp_completion = self
            .source
            // `lsp_types::CompletionListItemDefaults` has no `kind` field
            .lsp_completion(false)?;
        lsp_completion.kind
    }

    pub fn label(&self) -> Option<String> {
        self.source.lsp_completion(false).map(|lsp_completion| lsp_completion.label.clone())
    }

    pub fn filter_text(&self) -> &str {
        self.source.filter_text().unwrap_or_else(|| self.label.filter_text())
    }

    /// A key that can be used to sort completions when displaying
    /// them to the user.
    pub fn sort_key(&self) -> (usize, &str) {
        const DEFAULT_KIND_KEY: usize = 4;
        let kind_key = self
            .kind()
            .and_then(|lsp_completion_kind| match lsp_completion_kind {
                CompletionItemKind::KEYWORD => Some(0),
                CompletionItemKind::VARIABLE => Some(1),
                CompletionItemKind::CONSTANT => Some(2),
                CompletionItemKind::PROPERTY => Some(3),
                _ => None,
            })
            .unwrap_or(DEFAULT_KIND_KEY);
        (kind_key, self.label.filter_text())
    }

    /// Whether this completion is a snippet.
    pub fn is_snippet_kind(&self) -> bool {
        matches!(
            &self.source,
            CompletionSource::Lsp { lsp_completion, .. }
            if lsp_completion.kind == Some(CompletionItemKind::SNIPPET)
        )
    }

    /// Whether this completion is a snippet or snippet-style LSP completion.
    pub fn is_snippet(&self) -> bool {
        self.source
            // `lsp_types::CompletionListItemDefaults` has `insert_text_format` field
            .lsp_completion(true)
            .is_some_and(|lsp_completion| {
                lsp_completion.insert_text_format == Some(lsp_types::InsertTextFormat::SNIPPET)
            })
    }

    /// `None` unless the kind is [`CompletionItemKind::COLOR`].
    pub fn color(&self) -> Option<Hsla> {
        // `lsp_types::CompletionListItemDefaults` has no `kind` field
        let lsp_completion = self.source.lsp_completion(false)?;
        if lsp_completion.kind? == CompletionItemKind::COLOR {
            return color_extractor::extract_color(&lsp_completion);
        }
        None
    }
}

#[derive(Clone, Debug)]
pub enum CompletionDocumentation {
    /// There is no documentation for this completion.
    Undocumented,
    /// A single line of documentation.
    SingleLine(SharedString),
    /// Multiple lines of plain text documentation.
    MultiLinePlainText(SharedString),
    /// Markdown documentation.
    MultiLineMarkdown(SharedString),
    /// Both single line and multiple lines of plain text documentation.
    SingleLineAndMultiLinePlainText { single_line: SharedString, plain_text: Option<SharedString> },
}

impl From<lsp_types::Documentation> for CompletionDocumentation {
    fn from(docs: lsp_types::Documentation) -> Self {
        match docs {
            lsp_types::Documentation::String(text) => {
                if text.lines().count() <= 1 {
                    CompletionDocumentation::SingleLine(text.trim().to_owned().into())
                } else {
                    CompletionDocumentation::MultiLinePlainText(text.into())
                }
            }

            lsp_types::Documentation::MarkupContent(lsp_types::MarkupContent { kind, value }) => match kind {
                lsp_types::MarkupKind::PlainText => {
                    if value.lines().count() <= 1 {
                        CompletionDocumentation::SingleLine(value.into())
                    } else {
                        CompletionDocumentation::MultiLinePlainText(value.into())
                    }
                }

                lsp_types::MarkupKind::Markdown => CompletionDocumentation::MultiLineMarkdown(value.into()),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolLocation {
    InProject(ProjectPath),
    OutsideProject { abs_path: Arc<Path> },
}

impl SymbolLocation {
    pub(crate) fn file_name(&self) -> Option<&str> {
        match self {
            Self::InProject(path) => path.path.file_name(),
            Self::OutsideProject { abs_path, .. } => abs_path.file_name()?.to_str(),
        }
    }
}
