//! HTTP request/response primitives shared by the core and generated clients.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Header map used by requests. Keys are stored lower-case by [`HcClient`](crate::HcClient).
pub type Headers = BTreeMap<String, String>;

/// A value that can be sent as part of a `multipart/form-data` form.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FormValue {
    /// A plain text form field.
    Text(String),
    /// Raw bytes; the service receives a simple file part without a filename.
    Bytes(Vec<u8>),
    /// A file part with optional metadata.
    File {
        /// File bytes.
        data: Vec<u8>,
        /// Optional file name sent with the part.
        filename: Option<String>,
        /// Optional MIME type of the part.
        content_type: Option<String>,
    },
    /// Several parts sharing the same form field name.
    Parts(Vec<FormValue>),
}

impl Default for FormValue {
    fn default() -> Self {
        FormValue::Text(String::new())
    }
}

impl FormValue {
    /// Create a text form field.
    pub fn text(value: impl Into<String>) -> Self {
        FormValue::Text(value.into())
    }

    /// Create a binary form field.
    pub fn bytes(value: impl Into<Vec<u8>>) -> Self {
        FormValue::Bytes(value.into())
    }

    /// Create a file form field.
    pub fn file(data: impl Into<Vec<u8>>, filename: impl Into<String>) -> Self {
        FormValue::File {
            data: data.into(),
            filename: Some(filename.into()),
            content_type: None,
        }
    }

    /// Create a file form field read from a local path.
    pub fn from_path(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref();
        let data = std::fs::read(path)?;
        let filename = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned());
        Ok(FormValue::File {
            data,
            filename,
            content_type: None,
        })
    }

    /// Attach a content type to a file part.
    pub fn with_content_type(mut self, content_type: impl Into<String>) -> Self {
        if let FormValue::File { content_type: ct, .. } = &mut self {
            *ct = Some(content_type.into());
        }
        self
    }

    /// Attach a filename to a file part.
    pub fn with_filename(mut self, filename: impl Into<String>) -> Self {
        match &mut self {
            FormValue::File { filename: f, .. } => *f = Some(filename.into()),
            _ => {}
        }
        self
    }
}

impl From<&str> for FormValue {
    fn from(value: &str) -> Self {
        FormValue::Text(value.to_string())
    }
}
impl From<String> for FormValue {
    fn from(value: String) -> Self {
        FormValue::Text(value)
    }
}
impl From<Vec<u8>> for FormValue {
    fn from(value: Vec<u8>) -> Self {
        FormValue::Bytes(value)
    }
}
impl From<&[u8]> for FormValue {
    fn from(value: &[u8]) -> Self {
        FormValue::Bytes(value.to_vec())
    }
}
impl From<bool> for FormValue {
    fn from(value: bool) -> Self {
        FormValue::Text(value.to_string())
    }
}
impl From<f64> for FormValue {
    fn from(value: f64) -> Self {
        FormValue::Text(crate::util::number_to_string(value))
    }
}
macro_rules! form_value_from_int {
    ($($ty:ty),* $(,)?) => {
        $(impl From<$ty> for FormValue {
            fn from(value: $ty) -> Self {
                FormValue::Text(value.to_string())
            }
        })*
    };
}
form_value_from_int!(i8, i16, i32, i64, u8, u16, u32, u64, usize);

/// Convert a typed value into multipart/form parts.
///
/// This trait is used by generated clients; it is public so that generated code
/// in downstream crates can call it.
pub trait IntoFormParts {
    /// Append one or more parts for `name`.
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>);
}

impl IntoFormParts for FormValue {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        match self {
            FormValue::Parts(values) => {
                for value in values {
                    value.into_form_parts(name, out);
                }
            }
            other => out.push((name.to_string(), other.clone())),
        }
    }
}
impl IntoFormParts for str {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        out.push((name.to_string(), FormValue::Text(self.to_string())));
    }
}
impl IntoFormParts for String {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        out.push((name.to_string(), FormValue::Text(self.clone())));
    }
}
impl IntoFormParts for bool {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        out.push((name.to_string(), FormValue::Text(self.to_string())));
    }
}
impl IntoFormParts for f64 {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        out.push((
            name.to_string(),
            FormValue::Text(crate::util::number_to_string(*self)),
        ));
    }
}
macro_rules! form_parts_for_int {
    ($($ty:ty),* $(,)?) => {
        $(impl IntoFormParts for $ty {
            fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
                out.push((name.to_string(), FormValue::Text(self.to_string())));
            }
        })*
    };
}
form_parts_for_int!(i8, i16, i32, i64, u8, u16, u32, u64, usize);
impl<T: IntoFormParts + ?Sized> IntoFormParts for &T {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        (*self).into_form_parts(name, out);
    }
}
impl<T: IntoFormParts> IntoFormParts for Vec<T> {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        for value in self {
            value.into_form_parts(name, out);
        }
    }
}
impl<T: IntoFormParts> IntoFormParts for Option<T> {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        if let Some(value) = self {
            value.into_form_parts(name, out);
        }
    }
}
impl IntoFormParts for Value {
    fn into_form_parts(&self, name: &str, out: &mut Vec<(String, FormValue)>) {
        match self {
            Value::Null => {}
            Value::String(s) => out.push((name.to_string(), FormValue::Text(s.clone()))),
            Value::Bool(b) => out.push((name.to_string(), FormValue::Text(b.to_string()))),
            Value::Number(n) => out.push((name.to_string(), FormValue::Text(n.to_string()))),
            Value::Array(a) => {
                for value in a {
                    value.into_form_parts(name, out);
                }
            }
            Value::Object(_) => out.push((name.to_string(), FormValue::Text(self.to_string()))),
        }
    }
}

/// The body of an outgoing request.
#[derive(Debug, Clone)]
pub enum RequestBody {
    /// A JSON document.
    Json(Value),
    /// Form fields. Used for both `multipart/form-data` and
    /// `application/x-www-form-urlencoded`, decided by the content type.
    Form(Vec<(String, FormValue)>),
    /// Raw bytes with an optional content type override.
    Raw {
        /// Raw body bytes.
        data: Vec<u8>,
        /// Optional content type override for this body.
        content_type: Option<String>,
    },
}

/// Request description produced by generated clients before authentication.
#[derive(Debug, Clone, Default)]
pub struct HttpRequestOptions {
    /// HTTP method, e.g. `GET` or `POST`.
    pub method: String,
    /// URL path template, e.g. `/v1/{project_id}/vpcs`.
    pub url: String,
    /// Request content type. The client normalizes `application/json;...` to `application/json`.
    pub content_type: Option<String>,
    /// Query parameters as `(name, value)` pairs. Repeated names are allowed.
    pub query_params: Vec<(String, String)>,
    /// Values substituted into `{name}` placeholders in `url`.
    pub path_params: Vec<(String, String)>,
    /// Extra headers.
    pub headers: Headers,
    /// Request body.
    pub data: Option<RequestBody>,
    /// Response headers that should be copied into the parsed JSON response object.
    pub response_headers: Vec<String>,
}

/// A request after path substitution, before authentication.
#[derive(Debug, Clone, Default)]
pub struct HttpRequest {
    /// HTTP method.
    pub method: String,
    /// Base endpoint, e.g. `https://vpc.cn-north-4.myhuaweicloud.com`.
    pub endpoint: String,
    /// Path, already containing substituted path parameters.
    pub path: String,
    /// Query parameters.
    pub query_params: Vec<(String, String)>,
    /// Request headers. Header names are lower-case by the time this request is signed.
    pub headers: Headers,
    /// Request body.
    pub body: Option<RequestBody>,
    /// Response headers to expose on the typed response.
    pub response_headers: Vec<String>,
}

/// Raw HTTP response returned by the transport.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    /// Status code.
    pub status: u16,
    /// Response headers, keyed by lower-case name.
    pub headers: Headers,
    /// Raw response body bytes.
    pub body: Vec<u8>,
}

/// Case-insensitive header lookup.
pub fn header_get<'a>(headers: &'a Headers, name: &str) -> Option<&'a str> {
    headers
        .get(&name.to_ascii_lowercase())
        .or_else(|| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
        .map(String::as_str)
}

/// Insert a header, replacing any existing header with the same name regardless of case.
pub fn header_insert(headers: &mut Headers, name: impl Into<String>, value: impl Into<String>) {
    let name = name.into();
    let lower = name.to_ascii_lowercase();
    headers.retain(|k, _| !k.eq_ignore_ascii_case(&lower));
    headers.insert(lower, value.into());
}

/// Remove a header regardless of case.
pub fn header_remove(headers: &mut Headers, name: &str) {
    let lower = name.to_ascii_lowercase();
    headers.retain(|k, _| !k.eq_ignore_ascii_case(&lower));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_parts_from_values() {
        let mut parts = Vec::new();
        "hello".into_form_parts("a", &mut parts);
        vec!["x".to_string(), "y".to_string()].into_form_parts("b", &mut parts);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].1.into_text(), Some("hello".to_string()));
    }

    impl FormValue {
        fn into_text(&self) -> Option<String> {
            match self {
                FormValue::Text(s) => Some(s.clone()),
                _ => None,
            }
        }
    }
}
