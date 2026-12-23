use std::fmt::Debug;

use serde_json::Value;

mod base;
mod code_action;
mod code_lens;
mod color;
mod command;
mod completion;
mod configuration;
mod diagnostic;
mod document_diagnostic;
mod document_highlight;
mod document_link;
mod document_symbols;
mod edit;
pub mod error_codes;
mod file_operations;
mod folding_range;
mod formatting;
mod goto;
mod hover;
mod initialize;
mod inlay_hint;
mod inline_value;
mod linked_editing;
mod lsp_enum;
mod markup;
mod moniker;
pub mod notification;
mod progress;
mod references;
mod registration;
mod rename;
pub mod request;
mod selection_range;
mod semantic_tokens;
mod signature_help;
mod symbol;
mod text_document_sync;
mod trace;
mod type_hierarchy;
mod uri;
mod url_map;
mod watched_files;
mod window;
mod workspace_diagnostic;
mod workspace_folders;
mod workspace_symbols;

pub use base::CancelParams;
pub use base::LSPAny;
pub use base::Location;
pub use base::LocationLink;
pub use base::NumberOrString;
pub use base::OneOf;
pub use base::OptionalVersionedTextDocumentIdentifier;
pub use base::Position;
pub use base::PositionEncodingKind;
pub use base::Range;
pub use base::ResolveSupport;
pub use base::TagSupport;
pub use base::TextDocumentIdentifier;
pub use base::TextDocumentPositionParams;
pub use base::VersionedTextDocumentIdentifier;
pub use code_action::CodeAction;
pub use code_action::CodeActionClientCapabilities;
pub use code_action::CodeActionContext;
pub use code_action::CodeActionKind;
pub use code_action::CodeActionKindLiteralSupport;
pub use code_action::CodeActionLiteralSupport;
pub use code_action::CodeActionOptions;
pub use code_action::CodeActionOrCommand;
pub use code_action::CodeActionParams;
pub use code_action::CodeActionProviderCapability;
pub use code_action::CodeActionResponse;
pub use code_lens::CodeLens;
pub use code_lens::CodeLensClientCapabilities;
pub use code_lens::CodeLensOptions;
pub use code_lens::CodeLensParams;
pub use code_lens::CodeLensWorkspaceClientCapabilities;
pub use color::Color;
pub use color::ColorInformation;
pub use color::ColorProviderCapability;
pub use color::ColorProviderOptions;
pub use color::DocumentColorClientCapabilities;
pub use color::DocumentColorParams;
pub use color::StaticTextDocumentColorProviderOptions;
pub use command::Command;
pub use command::ExecuteCommandClientCapabilities;
pub use command::ExecuteCommandOptions;
pub use command::ExecuteCommandParams;
pub use completion::CompletionClientCapabilities;
pub use completion::CompletionContext;
pub use completion::CompletionItem;
pub use completion::CompletionItemCapability;
pub use completion::CompletionItemKind;
pub use completion::CompletionItemLabelDetails;
pub use completion::CompletionItemTag;
pub use completion::CompletionListCapability;
pub use completion::CompletionListItemDefaults;
pub use completion::CompletionListItemDefaultsEditRange;
pub use completion::CompletionOptions;
pub use completion::CompletionParams;
pub use completion::CompletionRegistrationOptions;
pub use completion::CompletionResponse;
pub use completion::CompletionTextEdit;
pub use completion::CompletionTriggerKind;
pub use completion::InsertReplaceEdit;
pub use completion::InsertTextMode;
pub use completion::InsertTextModeSupport;
pub use configuration::ConfigurationItem;
pub use configuration::ConfigurationParams;
pub use configuration::DidChangeConfigurationClientCapabilities;
pub use configuration::DidChangeConfigurationParams;
pub use diagnostic::CodeDescription;
pub use diagnostic::Diagnostic;
pub use diagnostic::DiagnosticMessage;
pub use diagnostic::DiagnosticRelatedInformation;
pub use diagnostic::DiagnosticSeverity;
pub use diagnostic::DiagnosticTag;
pub use diagnostic::PublishDiagnosticsClientCapabilities;
pub use diagnostic::PublishDiagnosticsParams;
pub use document_diagnostic::DiagnosticClientCapabilities;
pub use document_diagnostic::DiagnosticOptions;
pub use document_diagnostic::DiagnosticServerCancellationData;
pub use document_diagnostic::DiagnosticServerCapabilities;
pub use document_diagnostic::DocumentDiagnosticParams;
pub use document_diagnostic::DocumentDiagnosticReport;
pub use document_diagnostic::DocumentDiagnosticReportKind;
pub use document_diagnostic::DocumentDiagnosticReportResult;
pub use document_diagnostic::FullDocumentDiagnosticReport;
pub use document_diagnostic::UnchangedDocumentDiagnosticReport;
pub use document_highlight::DocumentHighlight;
pub use document_highlight::DocumentHighlightClientCapabilities;
pub use document_highlight::DocumentHighlightKind;
pub use document_highlight::DocumentHighlightParams;
pub use document_link::DocumentLink;
pub use document_link::DocumentLinkClientCapabilities;
pub use document_link::DocumentLinkOptions;
pub use document_link::DocumentLinkParams;
pub use document_symbols::DocumentSymbol;
pub use document_symbols::DocumentSymbolClientCapabilities;
pub use document_symbols::DocumentSymbolParams;
pub use document_symbols::DocumentSymbolResponse;
pub use document_symbols::SymbolInformation;
pub use edit::AnnotatedTextEdit;
pub use edit::ApplyWorkspaceEditParams;
pub use edit::ApplyWorkspaceEditResponse;
pub use edit::ChangeAnnotationWorkspaceEditClientCapabilities;
pub use edit::CreateFile;
pub use edit::CreateFileOptions;
pub use edit::DeleteFile;
pub use edit::DeleteFileOptions;
pub use edit::DocumentChangeOperation;
pub use edit::DocumentChanges;
pub use edit::Edit;
pub use edit::FailureHandlingKind;
pub use edit::InsertTextFormat;
pub use edit::RenameFile;
pub use edit::RenameFileOptions;
pub use edit::ResourceOp;
pub use edit::ResourceOperationKind;
pub use edit::SnippetTextEdit;
pub use edit::StringValue;
pub use edit::TextDocumentEdit;
pub use edit::TextEdit;
pub use edit::WorkspaceEdit;
pub use edit::WorkspaceEditClientCapabilities;
pub use file_operations::FileOperationFilter;
pub use file_operations::FileOperationPatternKind;
pub use file_operations::FileOperationRegistrationOptions;
pub use file_operations::FileRename;
pub use file_operations::RenameFilesParams;
pub use file_operations::WorkspaceFileOperationsClientCapabilities;
pub use file_operations::WorkspaceFileOperationsServerCapabilities;
pub use folding_range::FoldingProviderOptions;
pub use folding_range::FoldingRange;
pub use folding_range::FoldingRangeCapability;
pub use folding_range::FoldingRangeClientCapabilities;
pub use folding_range::FoldingRangeKind;
pub use folding_range::FoldingRangeKindCapability;
pub use folding_range::FoldingRangeParams;
pub use folding_range::FoldingRangeProviderCapability;
pub use formatting::DocumentFormattingClientCapabilities;
pub use formatting::DocumentFormattingParams;
pub use formatting::DocumentOnTypeFormattingClientCapabilities;
pub use formatting::DocumentOnTypeFormattingOptions;
pub use formatting::DocumentOnTypeFormattingParams;
pub use formatting::DocumentRangeFormattingClientCapabilities;
pub use formatting::DocumentRangeFormattingParams;
pub use formatting::FormattingOptions;
pub use goto::DeclarationCapability;
pub use goto::DeclarationOptions;
pub use goto::DeclarationRegistrationOptions;
pub use goto::DefinitionOptions;
pub use goto::GotoCapability;
pub use goto::GotoDefinitionParams;
pub use goto::GotoDefinitionResponse;
pub use goto::ImplementationProviderCapability;
pub use goto::TypeDefinitionProviderCapability;
pub use hover::Hover;
pub use hover::HoverClientCapabilities;
pub use hover::HoverContents;
pub use hover::HoverParams;
pub use hover::HoverProviderCapability;
pub use initialize::ClientCapabilities;
pub use initialize::ClientInfo;
pub use initialize::DocumentFormattingOptions;
pub use initialize::DocumentHighlightOptions;
pub use initialize::DocumentRangeFormattingOptions;
pub use initialize::DocumentSymbolOptions;
pub use initialize::GeneralClientCapabilities;
pub use initialize::InitializeParams;
pub use initialize::InitializeResult;
pub use initialize::InitializedParams;
pub use initialize::ReferencesOptions;
pub use initialize::ServerCapabilities;
pub use initialize::ServerInfo;
pub use initialize::TextDocumentClientCapabilities;
pub use initialize::WorkspaceClientCapabilities;
pub use initialize::WorkspaceServerCapabilities;
pub use initialize::WorkspaceSymbolOptions;
pub use inlay_hint::InlayHint;
pub use inlay_hint::InlayHintClientCapabilities;
pub use inlay_hint::InlayHintKind;
pub use inlay_hint::InlayHintLabel;
pub use inlay_hint::InlayHintLabelPart;
pub use inlay_hint::InlayHintLabelPartTooltip;
pub use inlay_hint::InlayHintParams;
pub use inlay_hint::InlayHintServerCapabilities;
pub use inlay_hint::InlayHintTooltip;
pub use inlay_hint::InlayHintWorkspaceClientCapabilities;
pub use inline_value::InlineValueClientCapabilities;
pub use inline_value::InlineValueWorkspaceClientCapabilities;
pub use linked_editing::LinkedEditingRangeClientCapabilities;
pub use linked_editing::LinkedEditingRangeParams;
pub use linked_editing::LinkedEditingRangeServerCapabilities;
pub use linked_editing::LinkedEditingRanges;
pub use markup::Documentation;
pub use markup::LanguageString;
pub use markup::MarkedString;
pub use markup::MarkupContent;
pub use markup::MarkupKind;
pub use moniker::MonikerClientCapabilities;
pub use notification::ProgressParams;
pub use notification::ProgressParamsValue;
pub use progress::PartialResultParams;
pub use progress::ProgressToken;
pub use progress::WorkDoneProgress;
pub use progress::WorkDoneProgressCancelParams;
pub use progress::WorkDoneProgressCreateParams;
pub use progress::WorkDoneProgressParams;
pub use references::ReferenceClientCapabilities;
pub use references::ReferenceContext;
pub use references::ReferenceParams;
pub use registration::DocumentFilter;
pub use registration::DocumentSelector;
pub use registration::DynamicRegistrationClientCapabilities;
pub use registration::Registration;
pub use registration::RegistrationParams;
pub use registration::StaticTextDocumentRegistrationOptions;
pub use registration::TextDocumentRegistrationOptions;
pub use registration::Unregistration;
pub use registration::UnregistrationParams;
pub use rename::PrepareRenameResponse;
pub use rename::PrepareSupportDefaultBehavior;
pub use rename::RenameClientCapabilities;
pub use rename::RenameOptions;
pub use rename::RenameParams;
pub use selection_range::SelectionRangeClientCapabilities;
pub use semantic_tokens::SemanticTokenModifier;
pub use semantic_tokens::SemanticTokenType;
pub use semantic_tokens::SemanticTokensClientCapabilities;
pub use semantic_tokens::SemanticTokensClientCapabilitiesRequests;
pub use semantic_tokens::SemanticTokensDelta;
pub use semantic_tokens::SemanticTokensDeltaParams;
pub use semantic_tokens::SemanticTokensEdit;
pub use semantic_tokens::SemanticTokensFullDeltaResult;
pub use semantic_tokens::SemanticTokensFullOptions;
pub use semantic_tokens::SemanticTokensLegend;
pub use semantic_tokens::SemanticTokensOptions;
pub use semantic_tokens::SemanticTokensParams;
pub use semantic_tokens::SemanticTokensRegistrationOptions;
pub use semantic_tokens::SemanticTokensResult;
pub use semantic_tokens::SemanticTokensServerCapabilities;
pub use semantic_tokens::SemanticTokensWorkspaceClientCapabilities;
pub use semantic_tokens::TokenFormat;
pub use signature_help::SignatureHelpClientCapabilities;
pub use symbol::SymbolKind;
pub use symbol::SymbolKindCapability;
pub use symbol::SymbolTag;
pub use text_document_sync::DidChangeTextDocumentParams;
pub use text_document_sync::DidCloseTextDocumentParams;
pub use text_document_sync::DidOpenTextDocumentParams;
pub use text_document_sync::DidSaveTextDocumentParams;
pub use text_document_sync::SaveOptions;
pub use text_document_sync::TextDocumentContentChangeEvent;
pub use text_document_sync::TextDocumentItem;
pub use text_document_sync::TextDocumentSyncCapability;
pub use text_document_sync::TextDocumentSyncClientCapabilities;
pub use text_document_sync::TextDocumentSyncKind;
pub use text_document_sync::TextDocumentSyncOptions;
pub use text_document_sync::TextDocumentSyncSaveOptions;
pub use trace::LogTraceParams;
pub use trace::SetTraceParams;
pub use trace::TraceValue;
pub use type_hierarchy::TypeHierarchyClientCapabilities;
pub use uri::Uri;
pub use watched_files::DidChangeWatchedFilesClientCapabilities;
pub use watched_files::DidChangeWatchedFilesParams;
pub use watched_files::DidChangeWatchedFilesRegistrationOptions;
pub use watched_files::FileChangeType;
pub use watched_files::FileEvent;
pub use watched_files::FileSystemWatcher;
pub use watched_files::GlobPattern;
pub use watched_files::Pattern;
pub use watched_files::RelativePattern;
pub use watched_files::WatchKind;
pub use window::LogMessageParams;
pub use window::MessageActionItem;
pub use window::MessageActionItemCapabilities;
pub use window::MessageType;
pub use window::ShowDocumentClientCapabilities;
pub use window::ShowDocumentParams;
pub use window::ShowDocumentResult;
pub use window::ShowMessageParams;
pub use window::ShowMessageRequestClientCapabilities;
pub use window::ShowMessageRequestParams;
pub use window::WindowClientCapabilities;
pub use workspace_diagnostic::DiagnosticWorkspaceClientCapabilities;
pub use workspace_diagnostic::PreviousResultId;
pub use workspace_diagnostic::WorkspaceDiagnosticParams;
pub use workspace_diagnostic::WorkspaceDiagnosticReportResult;
pub use workspace_diagnostic::WorkspaceDocumentDiagnosticReport;
pub use workspace_diagnostic::WorkspaceFullDocumentDiagnosticReport;
pub use workspace_diagnostic::WorkspaceUnchangedDocumentDiagnosticReport;
pub use workspace_folders::DidChangeWorkspaceFoldersParams;
pub use workspace_folders::WorkspaceFolder;
pub use workspace_folders::WorkspaceFoldersChangeEvent;
pub use workspace_folders::WorkspaceFoldersServerCapabilities;
pub use workspace_symbols::WorkspaceSymbol;
pub use workspace_symbols::WorkspaceSymbolClientCapabilities;
pub use workspace_symbols::WorkspaceSymbolParams;
pub use workspace_symbols::WorkspaceSymbolResponse;

#[cfg(test)]
mod tests {
    use std::fmt::Debug;
    use std::str::FromStr as _;

    use serde::Deserialize;
    use serde::Serialize;

    use super::ConfigurationItem;
    use super::DiagnosticMessage;
    use super::InitializeParams;
    use super::LanguageString;
    use super::MarkedString;
    use super::MarkupContent;
    use super::MarkupKind;
    use super::NumberOrString;
    use super::OneOf;
    use super::ResolveSupport;
    use super::ResourceOperationKind;
    use super::Uri;
    use super::WatchKind;
    use super::WorkspaceEdit;
    use crate::registration::WorkDoneProgressOptions;

    pub(crate) fn test_serialization<SER>(ms: &SER, expected: &str)
    where
        SER: Serialize + for<'de> Deserialize<'de> + PartialEq + Debug,
    {
        let json_str = serde_json::to_string(ms).unwrap();
        assert_eq!(&json_str, expected);
        let deserialized: SER = serde_json::from_str(&json_str).unwrap();
        assert_eq!(&deserialized, ms);
    }

    pub(crate) fn test_deserialization<T>(json: &str, expected: &T)
    where
        T: for<'de> Deserialize<'de> + PartialEq + Debug,
    {
        let value = serde_json::from_str::<T>(json).unwrap();
        assert_eq!(&value, expected);
    }

    #[test]
    fn edit_deserializes_each_shape() {
        let range = r#"{"start":{"line":0,"character":1},"end":{"line":0,"character":2}}"#;
        let edit = |fields: &str| serde_json::from_str::<super::Edit>(&format!(r#"{{"range":{range},{fields}}}"#));

        assert!(matches!(edit(r#""newText":"a""#).unwrap(), super::Edit::Plain(e) if e.new_text == "a"));
        assert!(matches!(edit(r#""newText":"a","insertTextFormat":1"#).unwrap(), super::Edit::Plain(_)));
        assert!(matches!(
            edit(r#""newText":"a","annotationId":"x""#).unwrap(),
            super::Edit::Annotated(e) if e.text_edit.new_text == "a"
        ));
        assert!(matches!(
            edit(r#""snippet":{"kind":"snippet","value":"$0a"}"#).unwrap(),
            super::Edit::Snippet(e) if e.snippet.value == "$0a"
        ));
        // rust-analyzer's `experimental.snippetTextEdit`.
        assert!(matches!(
            edit(r#""newText":"let $0x","insertTextFormat":2"#).unwrap(),
            super::Edit::Snippet(e) if e.snippet.value == "let $0x"
        ));
        edit(r#""insertTextFormat":2"#).unwrap_err();
    }

    #[test]
    fn empty_params_serialize_as_objects() {
        // tsgo rejects `"params": null` for `initialized`.
        test_serialization(&super::InitializedParams {}, "{}");
        test_serialization(&crate::FoldingProviderOptions {}, "{}");
        test_serialization(&crate::ColorProviderOptions {}, "{}");
    }

    #[test]
    fn one_of() {
        test_serialization(&OneOf::<bool, ()>::Left(true), "true");
        test_serialization(&OneOf::<String, ()>::Left("abcd".into()), r#""abcd""#);
        test_serialization(
            &OneOf::<String, WorkDoneProgressOptions>::Right(WorkDoneProgressOptions {
                work_done_progress: Some(false),
            }),
            r#"{"workDoneProgress":false}"#,
        );
    }

    #[test]
    fn number_or_string() {
        test_serialization(&NumberOrString::Number(123), "123");

        test_serialization(&NumberOrString::String("abcd".into()), r#""abcd""#);
    }

    #[test]
    fn diagnostic_message() {
        test_serialization(&DiagnosticMessage::String("message".into()), r#""message""#);

        test_serialization(
            &DiagnosticMessage::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: "**message**".into(),
            }),
            r#"{"kind":"markdown","value":"**message**"}"#,
        );

        test_serialization(
            &DiagnosticMessage::MarkupContent(MarkupContent { kind: MarkupKind::PlainText, value: "message".into() }),
            r#"{"kind":"plaintext","value":"message"}"#,
        );
    }

    #[test]
    fn marked_string() {
        test_serialization(&MarkedString::String("xxx".into()), r#""xxx""#);

        test_serialization(
            &MarkedString::LanguageString(LanguageString { language: "lang".into(), value: "code".into() }),
            r#"{"language":"lang","value":"code"}"#,
        );
    }

    #[test]
    fn language_string() {
        test_serialization(
            &LanguageString { language: "LL".into(), value: "VV".into() },
            r#"{"language":"LL","value":"VV"}"#,
        );
    }

    #[test]
    fn workspace_edit() {
        use std::str::FromStr as _;

        test_serialization(
            &WorkspaceEdit {
                changes: Some(vec![].into_iter().collect()),
                document_changes: None,
                ..Default::default()
            },
            r#"{"changes":{}}"#,
        );

        test_serialization(&WorkspaceEdit { changes: None, document_changes: None, ..Default::default() }, "{}");

        test_serialization(
            &WorkspaceEdit {
                changes: Some(vec![(Uri::from_str("file://test").unwrap(), vec![])].into_iter().collect()),
                document_changes: None,
                ..Default::default()
            },
            r#"{"changes":{"file://test/":[]}}"#,
        );
    }

    #[test]
    fn resolve_support() {
        test_serialization(
            &ResolveSupport { properties: vec!["tooltip".into(), "label.command".into()] },
            r#"{"properties":["tooltip","label.command"]}"#,
        );
        test_serialization(&ResolveSupport::default(), r#"{"properties":[]}"#);
    }

    #[test]
    fn root_uri_can_be_missing() {
        serde_json::from_str::<InitializeParams>(r#"{ "capabilities": {} }"#).unwrap();
    }

    #[test]
    fn initialize_params_sends_root_uri_without_root_path() {
        let params =
            InitializeParams { root_uri: Some(Uri::from_str("file:///project").unwrap()), ..Default::default() };
        let json = serde_json::to_value(&params).unwrap();
        assert_eq!(json["rootUri"], "file:///project");
        assert!(json.get("rootPath").is_none());
    }

    #[test]
    fn watch_kind() {
        test_serialization(&WatchKind::Create, "1");
        test_serialization(&(WatchKind::Create | WatchKind::Change), "3");
        test_serialization(&(WatchKind::Create | WatchKind::Change | WatchKind::Delete), "7");
    }

    #[test]
    fn resource_operation_kind() {
        test_serialization(
            &vec![ResourceOperationKind::Create, ResourceOperationKind::Rename, ResourceOperationKind::Delete],
            r#"["create","rename","delete"]"#,
        );
    }

    #[test]
    fn configuration_item_deserialization() {
        // Valid URI parses correctly
        let item: ConfigurationItem =
            serde_json::from_str(r#"{"scopeUri": "file:///test.yaml", "section": "yaml"}"#).unwrap();
        assert_eq!(item.scope_uri.as_ref().map(|u| u.as_str()), Some("file:///test.yaml"));
        assert_eq!(item.section, Some("yaml".to_owned()));

        // Literal "null" string is treated as None (yaml-language-server sends this)
        let item: ConfigurationItem = serde_json::from_str(r#"{"scopeUri": "null", "section": "yaml"}"#).unwrap();
        assert_eq!(item.scope_uri, None);

        // JSON null is treated as None
        let item: ConfigurationItem = serde_json::from_str(r#"{"scopeUri": null, "section": "yaml"}"#).unwrap();
        assert_eq!(item.scope_uri, None);

        // Missing scopeUri defaults to None
        let item: ConfigurationItem = serde_json::from_str(r#"{"section": "yaml"}"#).unwrap();
        assert_eq!(item.scope_uri, None);

        // Missing section defaults to None
        let item: ConfigurationItem = serde_json::from_str(r#"{"scopeUri": "file:///test"}"#).unwrap();
        assert_eq!(item.section, None);
        assert!(item.scope_uri.is_some());

        // Empty string is treated as None
        let item: ConfigurationItem = serde_json::from_str(r#"{"scopeUri": "", "section": "yaml"}"#).unwrap();
        assert_eq!(item.scope_uri, None);

        // Malformed URI still produces an error
        serde_json::from_str::<ConfigurationItem>(r#"{"scopeUri": "not a valid uri", "section": "yaml"}"#).unwrap_err();
    }
}
