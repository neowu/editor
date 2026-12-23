use serde::Deserialize;
use serde::Serialize;

use crate::base::Range;
use crate::base::TextDocumentPositionParams;
use crate::progress::WorkDoneProgressParams;
use crate::registration::DynamicRegistrationClientCapabilities;
use crate::registration::StaticRegistrationOptions;
use crate::registration::TextDocumentRegistrationOptions;
use crate::registration::WorkDoneProgressOptions;

pub type LinkedEditingRangeClientCapabilities = DynamicRegistrationClientCapabilities;

#[derive(Debug, Eq, PartialEq, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedEditingRangeOptions {
    #[serde(flatten)]
    work_done_progress_options: WorkDoneProgressOptions,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedEditingRangeRegistrationOptions {
    #[serde(flatten)]
    text_document_registration_options: TextDocumentRegistrationOptions,

    #[serde(flatten)]
    linked_editing_range_options: LinkedEditingRangeOptions,

    #[serde(flatten)]
    static_registration_options: StaticRegistrationOptions,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum LinkedEditingRangeServerCapabilities {
    Simple(bool),
    Options(LinkedEditingRangeOptions),
    RegistrationOptions(LinkedEditingRangeRegistrationOptions),
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedEditingRangeParams {
    #[serde(flatten)]
    pub text_document_position_params: TextDocumentPositionParams,

    #[serde(flatten)]
    pub work_done_progress_params: WorkDoneProgressParams,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedEditingRanges {
    /// A list of ranges that can be renamed together. The ranges must have
    /// identical length and contain identical text content. The ranges cannot overlap.
    pub ranges: Vec<Range>,

    /// Describes valid contents for the ranges; defaults to the client's configured word pattern.
    #[serde(skip_serializing_if = "Option::is_none")]
    word_pattern: Option<String>,
}
