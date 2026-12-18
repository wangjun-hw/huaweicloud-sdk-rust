//! AKSK request signing.
//!
//! The two schemes implemented here match the Node.js SDK's `AKSKSigner` and
//! `DerivedAKSKSigner` (SDK-HMAC-SHA256 and V11-HMAC-SHA256).

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::auth::hkdf::derive_key_sha256;
use crate::http::HttpRequest;
use crate::util::url_encode;
use crate::SdkError;

type HmacSha256 = Hmac<Sha256>;

/// SHA-256 of the empty string.
pub const EMPTY_BODY_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
/// Signing algorithm name for AKSK signing.
pub const SDK_SIGNING_ALGORITHM: &str = "SDK-HMAC-SHA256";
/// Signing algorithm name for derived AKSK signing.
pub const V11_HMAC_SHA256: &str = "V11-HMAC-SHA256";

/// Marker type mirroring the Node.js `AKSKSigner` class.
pub struct AKSKSigner;

impl AKSKSigner {
    /// Sign a request with `SDK-HMAC-SHA256` and return all headers, including the
    /// authentication headers.
    pub fn sign(request: &HttpRequest, ak: &str, sk: &str) -> Result<BTreeMap<String, String>, SdkError> {
        sign_request(request, ak, sk)
    }
}

/// Marker type mirroring the Node.js `DerivedAKSKSigner` class.
pub struct DerivedAKSKSigner;

impl DerivedAKSKSigner {
    /// Sign a request with `V11-HMAC-SHA256`.
    pub fn sign(
        request: &HttpRequest,
        ak: &str,
        sk: &str,
        region_id: &str,
        service_name: &str,
    ) -> Result<BTreeMap<String, String>, SdkError> {
        sign_request_derived(request, ak, sk, region_id, service_name)
    }
}

/// Sign a request with `SDK-HMAC-SHA256`.
pub fn sign_request(
    request: &HttpRequest,
    ak: &str,
    sk: &str,
) -> Result<BTreeMap<String, String>, SdkError> {
    let prepared = prepare_canonical(request)?;

    let canonical_request = build_canonical_request(
        request,
        &prepared.canonical_uri,
        &prepared.canonical_query,
        &prepared.canonical_headers,
        &prepared.signed_headers,
        &prepared.payload_hash,
    );
    let canonical_request_hash = sha256_hex(canonical_request.as_bytes());

    let string_to_sign = format!(
        "{SDK_SIGNING_ALGORITHM}\n{}\n{}",
        prepared.date_time_stamp, canonical_request_hash
    );
    let signature = hmac_sha256_hex(sk.as_bytes(), string_to_sign.as_bytes())?;

    let mut headers = prepared.headers;
    headers.insert(
        "authorization".to_string(),
        format!(
            "{SDK_SIGNING_ALGORITHM} Access={ak}, SignedHeaders={}, Signature={signature}",
            prepared.signed_headers
        ),
    );
    Ok(headers)
}

/// Sign a request with the derived `V11-HMAC-SHA256` scheme.
pub fn sign_request_derived(
    request: &HttpRequest,
    ak: &str,
    sk: &str,
    region_id: &str,
    service_name: &str,
) -> Result<BTreeMap<String, String>, SdkError> {
    let prepared = prepare_canonical(request)?;

    let canonical_request = build_canonical_request(
        request,
        &prepared.canonical_uri,
        &prepared.canonical_query,
        &prepared.canonical_headers,
        &prepared.signed_headers,
        &prepared.payload_hash,
    );
    let canonical_request_hash = sha256_hex(canonical_request.as_bytes());

    let date_str = &prepared.date_time_stamp[..8.min(prepared.date_time_stamp.len())];
    let info = format!("{date_str}/{region_id}/{service_name}");
    let string_to_sign = format!(
        "{V11_HMAC_SHA256}\n{}\n{info}\n{canonical_request_hash}",
        prepared.date_time_stamp
    );
    let derivation_key = derive_key_sha256(ak, sk, &info)?;
    // The Node.js implementation hex-encodes the derived key and then uses that hex string
    // itself as the HMAC key.
    let signature = hmac_sha256_hex(derivation_key.as_bytes(), string_to_sign.as_bytes())?;

    let mut headers = prepared.headers;
    headers.insert(
        "authorization".to_string(),
        format!(
            "{V11_HMAC_SHA256} Credential={ak}/{info}, SignedHeaders={}, Signature={signature}",
            prepared.signed_headers
        ),
    );
    Ok(headers)
}

struct Prepared {
    date_time_stamp: String,
    headers: BTreeMap<String, String>,
    canonical_uri: String,
    canonical_query: String,
    canonical_headers: String,
    signed_headers: String,
    payload_hash: String,
}

fn prepare_canonical(request: &HttpRequest) -> Result<Prepared, SdkError> {
    let mut headers = normalize_headers(&request.headers);

    let date_time_stamp = match headers.get("x-sdk-date") {
        Some(value) => normalize_date(value),
        None => {
            let now = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
            headers.insert("x-sdk-date".to_string(), now.clone());
            now
        }
    };

    let endpoint = url::Url::parse(&request.endpoint)?;
    let mut host = endpoint.host_str().unwrap_or_default().to_string();
    if let Some(port) = endpoint.port() {
        host.push(':');
        host.push_str(&port.to_string());
    }
    if let Some(header_host) = headers.get("host") {
        host = header_host.clone();
    }
    headers.insert("host".to_string(), host);

    // Multipart content types carry a boundary that is generated by the HTTP layer, so the
    // Node.js signer excludes them from the signature.
    if let Some(content_type) = headers.get("content-type") {
        if content_type.contains("multipart/form-data") {
            headers.remove("content-type");
        }
    }

    let canonical_uri = canonical_uri(&request.path);
    let canonical_query = canonical_query_string(&request.query_params);

    let sorted_keys: Vec<String> = {
        let mut keys: Vec<String> = headers.keys().cloned().collect();
        keys.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        keys
    };
    let signed_headers = sorted_keys.join(";").to_lowercase();
    let canonical_headers = build_canonical_headers(&headers);
    let payload_hash = build_payload_hash(request, &headers)?;

    Ok(Prepared {
        date_time_stamp,
        headers,
        canonical_uri,
        canonical_query,
        canonical_headers,
        signed_headers,
        payload_hash,
    })
}

fn normalize_headers(headers: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut normalized = BTreeMap::new();
    for (name, value) in headers {
        normalized.insert(name.to_ascii_lowercase(), value.clone());
    }
    normalized
}

fn normalize_date(value: &str) -> String {
    if let Ok(dt) = DateTime::parse_from_rfc3339(value) {
        return dt
            .with_timezone(&Utc)
            .format("%Y%m%dT%H%M%SZ")
            .to_string();
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S") {
        return format!("{}Z", dt.format("%Y%m%dT%H%M%S"));
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%SZ") {
        return dt.format("%Y%m%dT%H%M%SZ").to_string();
    }
    value.to_string()
}

fn canonical_uri(path: &str) -> String {
    let path = if path.is_empty() { "/" } else { path };
    let path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let mut encoded: Vec<String> = path.split('/').map(url_encode).collect();
    let mut result = encoded.join("/");
    if !result.ends_with('/') {
        result.push('/');
    }
    encoded.clear();
    result
}

fn canonical_query_string(params: &[(String, String)]) -> String {
    // Group values by key; sort keys and values like the Node.js implementation.
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, value) in params {
        grouped.entry(key.clone()).or_default().push(value.clone());
    }
    let mut parts = Vec::new();
    for (key, mut values) in grouped {
        values.sort();
        let encoded_key = url_encode(&key);
        for value in values {
            parts.push(format!("{encoded_key}={}", url_encode(&value)));
        }
    }
    parts.join("&")
}

fn build_canonical_headers(headers: &BTreeMap<String, String>) -> String {
    let mut entries: Vec<(&String, &String)> = headers.iter().collect();
    entries.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let mut result = String::new();
    for (key, value) in entries {
        result.push_str(&key.to_lowercase());
        result.push(':');
        result.push_str(value);
        result.push('\n');
    }
    result
}

fn build_payload_hash(
    request: &HttpRequest,
    headers: &BTreeMap<String, String>,
) -> Result<String, SdkError> {
    if let Some(hash) = headers.get("x-sdk-content-sha256") {
        return Ok(hash.clone());
    }
    match &request.body {
        None => Ok(EMPTY_BODY_SHA256.to_string()),
        Some(crate::http::RequestBody::Json(value)) => {
            let bytes = serde_json::to_vec(value)?;
            Ok(sha256_hex(&bytes))
        }
        Some(crate::http::RequestBody::Raw { data, .. }) => Ok(sha256_hex(data)),
        Some(crate::http::RequestBody::Form(_)) => {
            // Normally the credential layer adds `X-Sdk-Content-Sha256: UNSIGNED-PAYLOAD`
            // for non-JSON requests. If the signer is called directly, behave like the
            // Node.js SDK and hash the JSON stringification fallback.
            Ok(sha256_hex(b"{}"))
        }
    }
}

fn build_canonical_request(
    request: &HttpRequest,
    canonical_uri: &str,
    canonical_query: &str,
    canonical_headers: &str,
    signed_headers: &str,
    payload_hash: &str,
) -> String {
    [
        request.method.as_str(),
        canonical_uri,
        canonical_query,
        canonical_headers,
        signed_headers,
        payload_hash,
    ]
    .join("\n")
}

/// Lower-case hex SHA-256.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// Lower-case hex HMAC-SHA256.
pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> Result<String, SdkError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|e| SdkError::sdk_exception(format!("Failed to sign request: {e}")))?;
    mac.update(data);
    Ok(hex::encode(mac.finalize().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::HttpRequest;

    fn request() -> HttpRequest {
        HttpRequest {
            method: "GET".to_string(),
            endpoint: "https://vpc.cn-north-4.myhuaweicloud.com".to_string(),
            path: "/v1/{project_id}/vpcs".to_string(),
            query_params: vec![("limit".to_string(), "1".to_string())],
            headers: BTreeMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: None,
            response_headers: vec![],
        }
    }

    #[test]
    fn canonical_uri_has_trailing_slash_and_escapes() {
        assert_eq!(canonical_uri("/v1/vpcs"), "/v1/vpcs/");
        assert_eq!(canonical_uri("/v1/a b"), "/v1/a%20b/");
    }

    #[test]
    fn canonical_query_sorts_keys_and_values() {
        let params = vec![
            ("b".to_string(), "2".to_string()),
            ("a".to_string(), "z".to_string()),
            ("a".to_string(), "a".to_string()),
        ];
        assert_eq!(canonical_query_string(&params), "a=a&a=z&b=2");
    }

    #[test]
    fn sign_with_fixed_date_is_deterministic() {
        let mut req = request();
        req.headers
            .insert("x-sdk-date".to_string(), "20240101T000000Z".to_string());
        let headers = sign_request(&req, "AK", "SK").unwrap();
        assert_eq!(headers.get("x-sdk-date").unwrap(), "20240101T000000Z");
        assert_eq!(headers.get("host").unwrap(), "vpc.cn-north-4.myhuaweicloud.com");
        assert!(headers.get("authorization").unwrap().starts_with("SDK-HMAC-SHA256 Access=AK, SignedHeaders="));
    }

    #[test]
    fn derived_sign_with_fixed_date_is_deterministic() {
        let mut req = request();
        req.headers
            .insert("x-sdk-date".to_string(), "20240101T000000Z".to_string());
        let headers = sign_request_derived(&req, "AK", "SK", "cn-north-4", "ecs").unwrap();
        assert!(headers
            .get("authorization")
            .unwrap()
            .starts_with("V11-HMAC-SHA256 Credential=AK/20240101/cn-north-4/ecs"));
    }
}
