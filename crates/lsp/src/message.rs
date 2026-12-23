use std::any::TypeId;
use std::error;
use std::fmt;
use std::fmt::Display;

use exception::Exception;
use exception::exception;
use lsp_types::DiagnosticServerCancellationData;
use lsp_types::error_codes::CONTENT_MODIFIED;
use lsp_types::error_codes::REQUEST_FAILED;
use lsp_types::error_codes::SERVER_CANCELLED;
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::value::RawValue;

pub(crate) const JSON_RPC_VERSION: &str = "2.0";

pub(crate) const CONTENT_LEN_HEADER: &str = "Content-Length: ";

#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    Int(i32),
    Str(String),
}

fn is_unit<T: 'static>(_: &T) -> bool {
    TypeId::of::<T>() == TypeId::of::<()>()
}

pub(crate) fn deserialize_params<T: DeserializeOwned + 'static>(params: Value) -> serde_json::Result<T> {
    if TypeId::of::<T>() == TypeId::of::<()>() {
        serde_json::from_value(Value::Null)
    } else {
        serde_json::from_value(params)
    }
}

pub(crate) fn deserialize_result<T: DeserializeOwned + 'static>(result: &str) -> serde_json::Result<T> {
    if TypeId::of::<T>() == TypeId::of::<()>() { serde_json::from_str("null") } else { serde_json::from_str(result) }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Request<'a, T>
where
    T: 'static,
{
    pub(crate) jsonrpc: &'static str,
    pub(crate) id: RequestId,
    pub(crate) method: &'a str,
    #[serde(default, skip_serializing_if = "is_unit")]
    pub(crate) params: T,
}

/// Language server protocol RPC request response message before it is deserialized into a concrete type.
#[derive(Serialize, Deserialize)]
pub(crate) struct AnyResponse<'a> {
    pub(crate) jsonrpc: &'a str,
    pub(crate) id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<ResponseError>,
    #[serde(borrow, skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<&'a RawValue>,
}

#[derive(Serialize)]
pub(crate) struct Response<T> {
    pub(crate) jsonrpc: &'static str,
    pub(crate) id: RequestId,
    #[serde(flatten)]
    pub(crate) value: LspResult<T>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LspResult<T> {
    #[serde(rename = "result")]
    Ok(Option<T>),
    Error(Option<ResponseError>),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Notification<'a, T>
where
    T: 'static,
{
    pub(crate) jsonrpc: &'static str,
    #[serde(borrow)]
    pub(crate) method: &'a str,
    #[serde(default, skip_serializing_if = "is_unit")]
    pub(crate) params: T,
}

/// Language server RPC notification message before it is deserialized into a concrete type.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct NotificationOrRequest {
    #[serde(default)]
    pub(crate) id: Option<RequestId>,
    pub(crate) method: String,
    #[serde(default)]
    pub(crate) params: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "i64", into = "i64")]
pub(crate) enum ResponseErrorCode {
    ParseError,
    MethodNotFound,
    RequestFailed,
    ServerCancelled,
    ContentModified,
    Other(i64),
}

impl From<i64> for ResponseErrorCode {
    fn from(code: i64) -> Self {
        match code {
            -32700 => Self::ParseError,
            -32601 => Self::MethodNotFound,
            REQUEST_FAILED => Self::RequestFailed,
            SERVER_CANCELLED => Self::ServerCancelled,
            CONTENT_MODIFIED => Self::ContentModified,
            code => Self::Other(code),
        }
    }
}

impl From<ResponseErrorCode> for i64 {
    fn from(code: ResponseErrorCode) -> Self {
        match code {
            ResponseErrorCode::ParseError => -32700,
            ResponseErrorCode::MethodNotFound => -32601,
            ResponseErrorCode::RequestFailed => REQUEST_FAILED,
            ResponseErrorCode::ServerCancelled => SERVER_CANCELLED,
            ResponseErrorCode::ContentModified => CONTENT_MODIFIED,
            ResponseErrorCode::Other(code) => code,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ResponseError {
    code: ResponseErrorCode,
    message: String,
    #[serde(default)]
    data: Option<Value>,
}

impl ResponseError {
    pub(crate) fn new(code: ResponseErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }

    pub(crate) fn into_exception(self) -> RequestException {
        let exception = exception!("{}", self.message);
        if self.is_protocol_error() {
            RequestException::Other(exception)
        } else if self.should_retrigger() {
            RequestException::Retrigger(exception)
        } else if self.is_request_denied() {
            RequestException::Denied(exception)
        } else {
            RequestException::Failed(exception)
        }
    }

    pub(crate) fn method_not_found(method: &str) -> Self {
        Self::new(ResponseErrorCode::MethodNotFound, format!("Unrecognized method `{method}`"))
    }

    fn is_request_denied(&self) -> bool {
        self.code == ResponseErrorCode::ServerCancelled || self.code == ResponseErrorCode::ContentModified
    }

    /// The server rejected the request itself (parse, invalid request/params, unknown method),
    /// as opposed to failing to produce a result.
    fn is_protocol_error(&self) -> bool {
        matches!(i64::from(self.code), -32700 | -32600 | -32601 | -32602)
    }

    fn should_retrigger(&self) -> bool {
        self.code == ResponseErrorCode::ServerCancelled
            && self
                .data
                .clone()
                .and_then(|data| match serde_json::from_value::<DiagnosticServerCancellationData>(data) {
                    Ok(data) => Some(data),
                    Err(error) => {
                        log::error!("{error:#}");
                        None
                    }
                })
                .is_none_or(|data| data.retrigger_request)
    }
}

/// Why a request has no result.
#[derive(Debug, Clone)]
pub enum RequestException {
    /// The server cancelled the request and asks for it again.
    Retrigger(Exception),
    /// The server cancelled the request, or its content was modified meanwhile.
    Denied(Exception),
    /// The server answered with any other error of its own, so it is working.
    Failed(Exception),
    /// No usable answer: timeout, dead connection, malformed response, or the server rejected the
    /// request itself (parse error, invalid request or params, unknown method).
    Other(Exception),
}

impl RequestException {
    /// Replaces the exception, usually to stack context on it, keeping the variant.
    pub fn map(self, f: impl FnOnce(Exception) -> Exception) -> Self {
        match self {
            Self::Retrigger(exception) => Self::Retrigger(f(exception)),
            Self::Denied(exception) => Self::Denied(f(exception)),
            Self::Failed(exception) => Self::Failed(f(exception)),
            Self::Other(exception) => Self::Other(f(exception)),
        }
    }
}

/// Formats as its exception does.
impl Display for RequestException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Retrigger(exception) | Self::Denied(exception) | Self::Failed(exception) | Self::Other(exception) => {
                Display::fmt(exception, f)
            }
        }
    }
}

impl From<RequestException> for Exception {
    fn from(error: RequestException) -> Self {
        match error {
            RequestException::Retrigger(exception)
            | RequestException::Denied(exception)
            | RequestException::Failed(exception)
            | RequestException::Other(exception) => exception,
        }
    }
}

impl From<Exception> for RequestException {
    fn from(exception: Exception) -> Self {
        Self::Other(exception)
    }
}

impl Display for ResponseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl error::Error for ResponseError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_error_into_exception_keeps_its_kind() {
        let error = |code: i64| ResponseError::new(code.into(), "message").into_exception();
        // method not found, invalid params
        assert!(matches!(error(-32601), RequestException::Other(_)));
        assert!(matches!(error(-32602), RequestException::Other(_)));
        assert!(matches!(error(SERVER_CANCELLED), RequestException::Retrigger(_)));
        assert!(matches!(error(CONTENT_MODIFIED), RequestException::Denied(_)));
        // terraform-ls "no reference origin found", internal error
        assert!(matches!(error(-32098), RequestException::Failed(_)));
        assert!(matches!(error(-32603), RequestException::Failed(_)));
        assert_eq!(Exception::from(error(REQUEST_FAILED)).message, "message");
    }

    #[test]
    fn request_exception_map_keeps_the_variant() {
        let wrap = |error: RequestException| error.map(|error| exception!(source = error, "context"));
        assert!(matches!(wrap(RequestException::Retrigger(exception!("a"))), RequestException::Retrigger(_)));
        assert!(matches!(wrap(RequestException::Denied(exception!("a"))), RequestException::Denied(_)));
        assert!(matches!(wrap(RequestException::Failed(exception!("a"))), RequestException::Failed(_)));
        let other = wrap(RequestException::from(exception!("a")));
        assert!(matches!(other, RequestException::Other(_)));
        let exception = Exception::from(other);
        assert_eq!(exception.message, "context");
        assert_eq!(exception.source.unwrap().message, "a");
    }

    #[test]
    fn protocol_errors_are_the_json_rpc_request_rejections() {
        for code in [-32700, -32600, -32601, -32602] {
            assert!(ResponseError::new(code.into(), "").is_protocol_error(), "{code}");
        }
        // internal error, server-defined, request failed, server cancelled, content modified
        for code in [-32603, -32098, -32803, -32802, -32801] {
            assert!(!ResponseError::new(code.into(), "").is_protocol_error(), "{code}");
        }
    }
}
