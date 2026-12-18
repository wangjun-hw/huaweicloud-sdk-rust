//! Small helpers shared by the core and generated code.

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::Value;

/// Characters left unescaped by the signing algorithm: RFC 3986 unreserved characters.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Percent-encode a string like the Node.js SDK's `urlEncode` helper.
pub fn url_encode(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

/// Percent-encode a path segment.
pub fn encode_path_segment(value: &str) -> String {
    url_encode(value)
}

/// Format a floating point number the way JavaScript's `String(number)` would for the
/// common cases.
pub fn number_to_string(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e21 {
        // JS prints integral numbers without a trailing `.0`.
        return format!("{:.0}", value);
    }
    value.to_string()
}

/// Convert a value into the textual representation used for headers and path parameters.
pub trait ToParamString {
    /// Convert into string form.
    fn to_param_string(&self) -> String;
}

impl ToParamString for str {
    fn to_param_string(&self) -> String {
        self.to_string()
    }
}
impl ToParamString for String {
    fn to_param_string(&self) -> String {
        self.clone()
    }
}
impl ToParamString for bool {
    fn to_param_string(&self) -> String {
        self.to_string()
    }
}
impl ToParamString for f64 {
    fn to_param_string(&self) -> String {
        number_to_string(*self)
    }
}
macro_rules! param_string_for_int {
    ($($ty:ty),* $(,)?) => {
        $(impl ToParamString for $ty {
            fn to_param_string(&self) -> String {
                self.to_string()
            }
        })*
    };
}
param_string_for_int!(i8, i16, i32, i64, u8, u16, u32, u64, usize);
impl ToParamString for Value {
    fn to_param_string(&self) -> String {
        match self {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }
}
impl ToParamString for crate::http::FormValue {
    fn to_param_string(&self) -> String {
        match self {
            crate::http::FormValue::Text(s) => s.clone(),
            crate::http::FormValue::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
            crate::http::FormValue::File { data, .. } => String::from_utf8_lossy(data).into_owned(),
            crate::http::FormValue::Parts(parts) => parts
                .iter()
                .map(ToParamString::to_param_string)
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

/// Convert any supported value to a string.
pub fn param_to_string<T: ToParamString + ?Sized>(value: &T) -> String {
    value.to_param_string()
}

/// A value that can be appended to a query string.
pub trait QueryValue {
    /// Append this value (possibly several times for sequences) to a query parameter list.
    fn push_query(&self, name: &str, out: &mut Vec<(String, String)>);
}

macro_rules! query_value_via_param_string {
    ($($ty:ty),* $(,)?) => {
        $(impl QueryValue for $ty {
            fn push_query(&self, name: &str, out: &mut Vec<(String, String)>) {
                out.push((name.to_string(), self.to_param_string()));
            }
        })*
    };
}
query_value_via_param_string!(
    str, String, bool, f64, i8, i16, i32, i64, u8, u16, u32, u64, usize, Value,
    crate::http::FormValue
);

impl<T: QueryValue> QueryValue for Vec<T> {
    fn push_query(&self, name: &str, out: &mut Vec<(String, String)>) {
        for value in self {
            value.push_query(name, out);
        }
    }
}

impl<T: QueryValue> QueryValue for Option<T> {
    fn push_query(&self, name: &str, out: &mut Vec<(String, String)>) {
        if let Some(value) = self {
            value.push_query(name, out);
        }
    }
}

/// Append a value to a list of query parameters.
pub fn push_query_param<T: QueryValue + ?Sized>(
    out: &mut Vec<(String, String)>,
    name: &str,
    value: &T,
) {
    value.push_query(name, out);
}

/// Serialize a list of query parameters using the same escaping rules as the Node.js SDK.
pub fn encode_query(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Serialize a list of form fields as `application/x-www-form-urlencoded`.
pub fn encode_urlencoded(parts: &[(String, crate::http::FormValue)]) -> Result<String, crate::SdkError> {
    let mut out = String::new();
    for (name, value) in parts {
        let text = match value {
            crate::http::FormValue::Text(text) => text.clone(),
            crate::http::FormValue::Bytes(bytes) => {
                // The Node.js URLSearchParams implementation stringifies values; for binary
                // data this is not useful, so fail loudly rather than silently corrupting it.
                let _ = bytes;
                return Err(crate::SdkError::sdk_exception(format!(
                    "form field `{name}` contains binary data, which is only supported for multipart/form-data"
                )));
            }
            crate::http::FormValue::File { .. } => {
                return Err(crate::SdkError::sdk_exception(format!(
                    "form field `{name}` is a file, which is only supported for multipart/form-data"
                )));
            }
            crate::http::FormValue::Parts(values) => values
                .iter()
                .map(ToParamString::to_param_string)
                .collect::<Vec<_>>()
                .join(","),
        };
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(&format!("{}={}", url_encode(name), url_encode(&text)));
    }
    Ok(out)
}

/// Substitute `{name}` placeholders in a path without encoding the values.
pub fn substitute_path(path: &str, params: &[(String, String)]) -> String {
    let mut result = path.to_string();
    for (name, value) in params {
        result = result.replace(&format!("{{{name}}}"), value);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_match_expected() {
        assert_eq!(url_encode("a b/c~"), "a%20b%2Fc~");
        assert_eq!(number_to_string(10.0), "10");
        assert_eq!(number_to_string(-0.0), "0");
    }

    #[test]
    fn query_encoding_is_sorted_by_signer_not_here() {
        let params = vec![("a".to_string(), "x y".to_string())];
        assert_eq!(encode_query(&params), "a=x%20y");
    }
}
