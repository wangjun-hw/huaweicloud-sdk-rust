//! Error types for the Huawei Cloud SDK for Rust.
//!
//! The hierarchy mirrors the Node.js SDK: `SdkException`, `ServiceResponseException`,
//! `ClientRequestException` and `ServerResponseException` are all represented by
//! [`SdkError`] variants that expose the same fields.

use std::fmt;

use serde_json::Value;

/// Fields shared by the service response exception family.
#[derive(Debug, Clone, Default)]
pub struct ServiceResponseException {
    /// HTTP status code returned by the service.
    pub http_status_code: Option<u16>,
    /// Human readable error message.
    pub error_msg: Option<String>,
    /// Machine readable error code (`error.code` or `error_code`).
    pub error_code: Option<String>,
    /// Request id returned by the service (`x-request-id`).
    pub request_id: Option<String>,
    /// Optional encoded authorization message.
    pub encoded_authorization_message: Option<String>,
}

impl fmt::Display for ServiceResponseException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}",
            self.error_code.as_deref().unwrap_or("ServiceResponseException"),
            self.error_msg.as_deref().unwrap_or("service returned an error")
        )
    }
}

/// All errors produced by this SDK.
#[derive(Debug, thiserror::Error)]
pub enum SdkError {
    /// A required parameter was missing or empty.
    #[error("Required parameter {0} is missing")]
    MissingParameter(String),

    /// Credentials are missing or invalid for the requested operation.
    #[error("Invalid credentials: {0}")]
    InvalidCredentials(String),

    /// The requested endpoint or region is invalid.
    #[error("Invalid endpoint: {0}")]
    InvalidEndpoint(String),

    /// A region id was empty or unknown.
    #[error("{0}")]
    InvalidRegion(String),

    /// JSON (de)serialization error.
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// URL parsing error.
    #[error("URL error: {0}")]
    Url(#[from] url::ParseError),

    /// Transport error from the HTTP client.
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    /// Filesystem error.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Generic SDK exception, mirrors `SdkException`.
    #[error("{0}")]
    SdkException(String),

    /// 4xx response, mirrors `ClientRequestException`.
    #[error("ClientRequestException: {0}")]
    ClientRequest(ServiceResponseException),

    /// 5xx response, mirrors `ServerResponseException`.
    #[error("ServerResponseException: {0}")]
    ServerResponse(ServiceResponseException),

    /// Other service response failure.
    #[error("ServiceResponseException: {0}")]
    ServiceResponse(ServiceResponseException),
}

impl SdkError {
    /// Create a missing parameter error.
    pub fn missing_parameter(name: impl Into<String>) -> Self {
        SdkError::MissingParameter(name.into())
    }

    /// Create a generic SDK exception.
    pub fn sdk_exception(message: impl Into<String>) -> Self {
        SdkError::SdkException(message.into())
    }

    /// The HTTP status code, when the error came from a service response.
    pub fn status_code(&self) -> Option<u16> {
        match self {
            SdkError::ClientRequest(e)
            | SdkError::ServerResponse(e)
            | SdkError::ServiceResponse(e) => e.http_status_code,
            _ => None,
        }
    }

    /// The structured service error, when present.
    pub fn service_error(&self) -> Option<&ServiceResponseException> {
        match self {
            SdkError::ClientRequest(e)
            | SdkError::ServerResponse(e)
            | SdkError::ServiceResponse(e) => Some(e),
            _ => None,
        }
    }

    /// The service error code, when present.
    pub fn error_code(&self) -> Option<&str> {
        self.service_error().and_then(|e| e.error_code.as_deref())
    }

    /// The service error message, when present.
    pub fn error_message(&self) -> Option<&str> {
        self.service_error().and_then(|e| e.error_msg.as_deref())
    }

    /// The request id reported by the service, when present.
    pub fn request_id(&self) -> Option<&str> {
        self.service_error().and_then(|e| e.request_id.as_deref())
    }
}

/// Convert an error response body and metadata into the matching [`SdkError`],
/// following `ExceptionUtil.generalException` in the Node.js SDK.
pub(crate) fn general_exception(
    status: u16,
    data: Option<&Value>,
    fallback_message: Option<&str>,
    request_id: Option<String>,
) -> SdkError {
    let (error_code, error_msg, encoded_authorization_message) = extract_error_fields(data);

    let error_msg = error_msg.or_else(|| fallback_message.map(ToOwned::to_owned));
    let exception = ServiceResponseException {
        http_status_code: Some(status),
        error_msg,
        error_code,
        request_id,
        encoded_authorization_message,
    };

    if (400..500).contains(&status) {
        SdkError::ClientRequest(exception)
    } else if (500..600).contains(&status) {
        SdkError::ServerResponse(exception)
    } else {
        SdkError::ServiceResponse(exception)
    }
}

fn extract_error_fields(
    data: Option<&Value>,
) -> (Option<String>, Option<String>, Option<String>) {
    let Some(data) = data else {
        return (None, None, None);
    };

    let nested = data.get("error");
    let error_code = nested
        .and_then(|v| v.get("code"))
        .and_then(Value::as_str)
        .or_else(|| data.get("error_code").and_then(Value::as_str))
        .map(ToOwned::to_owned);
    let error_msg = nested
        .and_then(|v| v.get("message"))
        .and_then(Value::as_str)
        .or_else(|| data.get("error_msg").and_then(Value::as_str))
        .map(ToOwned::to_owned);
    let encoded = nested
        .and_then(|v| v.get("encoded_authorization_message"))
        .and_then(Value::as_str)
        .or_else(|| {
            data.get("encoded_authorization_message")
                .and_then(Value::as_str)
        })
        .map(ToOwned::to_owned);

    (error_code, error_msg, encoded)
}

impl From<ServiceResponseException> for SdkError {
    fn from(value: ServiceResponseException) -> Self {
        match value.http_status_code {
            Some(code) if (400..500).contains(&code) => SdkError::ClientRequest(value),
            Some(code) if (500..600).contains(&code) => SdkError::ServerResponse(value),
            _ => SdkError::ServiceResponse(value),
        }
    }
}
