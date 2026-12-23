use std::fmt;
use std::fmt::Debug;
use std::fmt::Formatter;
use std::str::FromStr as _;

use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;
use serde::de::Error as Error_;
use serde_json::Value;

use crate::base::Location;
use crate::base::NumberOrString;
use crate::base::Range;
use crate::base::TagSupport;
use crate::lsp_enum::lsp_enum;
use crate::markup::MarkupContent;
use crate::uri::Uri;

/// `MarkupContent` is guarded by `textDocument.diagnostic.markupMessageSupport`.
#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum DiagnosticMessage {
    String(String),
    MarkupContent(MarkupContent),
}

impl DiagnosticMessage {
    /// Returns the raw text of the message, regardless of its markup kind.
    fn as_str(&self) -> &str {
        match self {
            DiagnosticMessage::String(message) => message,
            DiagnosticMessage::MarkupContent(markup) => &markup.value,
        }
    }
}

impl Default for DiagnosticMessage {
    fn default() -> Self {
        DiagnosticMessage::String(String::new())
    }
}

impl From<String> for DiagnosticMessage {
    fn from(message: String) -> Self {
        DiagnosticMessage::String(message)
    }
}

impl From<&str> for DiagnosticMessage {
    fn from(message: &str) -> Self {
        DiagnosticMessage::String(message.to_owned())
    }
}

impl From<MarkupContent> for DiagnosticMessage {
    fn from(markup: MarkupContent) -> Self {
        DiagnosticMessage::MarkupContent(markup)
    }
}

impl fmt::Display for DiagnosticMessage {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Represents a diagnostic, such as a compiler error or warning.
/// Diagnostic objects are only valid in the scope of a resource.
#[derive(Debug, Eq, PartialEq, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    /// The range at which the message applies.
    pub range: Range,

    /// The diagnostic's severity. Can be omitted. If omitted it is up to the
    /// client to interpret diagnostics as error, warning, info or hint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<DiagnosticSeverity>,

    /// The diagnostic's code. Can be omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<NumberOrString>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_description: Option<CodeDescription>,

    /// A human-readable string describing the source of this
    /// diagnostic, e.g. 'typescript' or 'super lint'.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,

    /// `MarkupContent` is guarded by `textDocument.diagnostic.markupMessageSupport`.
    pub message: DiagnosticMessage,

    /// An array of related diagnostic information, e.g. when symbol-names within
    /// a scope collide all definitions can be marked via this property.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_information: Option<Vec<DiagnosticRelatedInformation>>,

    /// Additional metadata about the diagnostic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<DiagnosticTag>>,

    /// Preserved between `textDocument/publishDiagnostics` and `textDocument/codeAction`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

pub(crate) fn deserialize_optional_uri<'de, D>(deserializer: D) -> Result<Option<Uri>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    match opt {
        Some(s) if s.is_empty() || s == "null" => Ok(None),
        Some(s) => Uri::from_str(&s).map(Some).map_err(Error_::custom),
        None => Ok(None),
    }
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeDescription {
    #[serde(deserialize_with = "deserialize_optional_uri")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<Uri>,
}

/// The protocol currently supports the following diagnostic severities:
#[derive(Eq, PartialEq, Ord, PartialOrd, Clone, Copy, Deserialize, Serialize)]
#[serde(transparent)]
pub struct DiagnosticSeverity(i32);

/// Points to code locations that cause or relate to a diagnostic, e.g. a duplicate symbol.
#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
pub struct DiagnosticRelatedInformation {
    /// The location of this related diagnostic information.
    pub location: Location,

    /// The message of this related diagnostic information.
    pub message: String,
}

/// The diagnostic tags.
#[derive(Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(transparent)]
pub struct DiagnosticTag(i32);

#[derive(Debug, Eq, PartialEq, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishDiagnosticsClientCapabilities {
    /// Whether the clients accepts diagnostics with related information.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_information: Option<bool>,

    /// Client supports the tag property to provide meta data about a diagnostic.
    /// Clients supporting tags have to handle unknown tags gracefully.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "TagSupport::deserialize_compat")]
    pub tag_support: Option<TagSupport<DiagnosticTag>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_support: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_description_support: Option<bool>,

    /// Whether `data` is preserved between `textDocument/publishDiagnostics` and `textDocument/codeAction`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_support: Option<bool>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
pub struct PublishDiagnosticsParams {
    /// The URI for which diagnostic information is reported.
    pub uri: Uri,

    /// An array of diagnostic information items.
    pub diagnostics: Vec<Diagnostic>,

    /// Optional the version number of the document the diagnostics are published for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i32>,
}

lsp_enum! {
impl DiagnosticSeverity {
    /// Reports an error.
    pub const ERROR: DiagnosticSeverity = DiagnosticSeverity(1);
    /// Reports a warning.
    pub const WARNING: DiagnosticSeverity = DiagnosticSeverity(2);
    /// Reports an information.
    pub const INFORMATION: DiagnosticSeverity = DiagnosticSeverity(3);
    /// Reports a hint.
    pub const HINT: DiagnosticSeverity = DiagnosticSeverity(4);
}
}

lsp_enum! {
impl DiagnosticTag {
    /// Clients may render it faded out instead of with an error squiggle.
    pub const UNNECESSARY: DiagnosticTag = DiagnosticTag(1);

    /// Deprecated or obsolete code.
    /// Clients are allowed to rendered diagnostics with this tag strike through.
    pub const DEPRECATED: DiagnosticTag = DiagnosticTag(2);
}
}
