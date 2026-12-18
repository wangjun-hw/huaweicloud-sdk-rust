//! Generic client runtime: request preparation, credential application, HTTP transport,
//! response parsing and endpoint failover.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use reqwest::header::{HeaderName, HeaderValue, CONTENT_TYPE};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::auth::env;
use crate::auth::signer::sha256_hex;
use crate::error::general_exception;
use crate::http::{header_get, header_remove, FormValue, Headers, HttpRequest, HttpRequestOptions, HttpResponse, RequestBody};
use crate::util::{encode_query, encode_urlencoded, substitute_path};
use crate::response::SdkResponse;
use crate::{BasicCredentials, Credential, GlobalCredentials, Region, SdkError};

/// Options shared by all generated clients.
#[derive(Debug, Clone, Default)]
pub struct ClientOptions {
    /// Proxy URL, e.g. `http://127.0.0.1:8080`.
    pub proxy: Option<String>,
    /// Extra default headers. The SDK sets `accept` and `user-agent` by default.
    pub headers: Headers,
    /// Custom user agent suffix. When set, the final user agent is
    /// `huaweicloud-usdk-rust/<version>; <custom>`.
    pub custom_user_agent: Option<String>,
    /// Per-request timeout.
    pub timeout: Option<Duration>,
    /// Connection timeout.
    pub connect_timeout: Option<Duration>,
}

impl ClientOptions {
    /// Create default options.
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the proxy URL.
    pub fn with_proxy(mut self, proxy: impl Into<String>) -> Self {
        self.proxy = Some(proxy.into());
        self
    }
    /// Add or replace a default header.
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }
    /// Set a custom user agent suffix.
    pub fn with_custom_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.custom_user_agent = Some(user_agent.into());
        self
    }
    /// Set the per-request timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    /// Set the connection timeout.
    pub fn with_connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = Some(timeout);
        self
    }
}

/// A generic client builder, mirroring `ClientBuilder<T>` from the Node.js SDK.
///
/// Generated clients expose `XxxClient::new_builder()`, which returns
/// `ClientBuilder<XxxClient>`.
pub struct ClientBuilder<T> {
    init: fn(HcClient) -> T,
    endpoints: Vec<String>,
    credential: Option<Arc<dyn Credential>>,
    region: Option<Region>,
    options: ClientOptions,
    derived_auth_service_name: Option<String>,
}

impl<T> ClientBuilder<T> {
    /// Create a new builder that constructs `T` from the resulting [`HcClient`].
    pub fn new(init: fn(HcClient) -> T) -> Self {
        Self {
            init,
            endpoints: Vec::new(),
            credential: None,
            region: None,
            options: ClientOptions::default(),
            derived_auth_service_name: None,
        }
    }

    /// Set a single endpoint. Replaces previously configured endpoints.
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoints = vec![endpoint.into()];
        self
    }

    /// Set multiple endpoints. The first is primary, the second is used for failover.
    pub fn with_endpoints<I, S>(mut self, endpoints: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.endpoints = endpoints.into_iter().map(Into::into).collect();
        self
    }

    /// Set the credential.
    pub fn with_credential<C>(mut self, credential: C) -> Self
    where
        C: Credential + 'static,
    {
        self.credential = Some(Arc::new(credential));
        self
    }

    /// Set a shared credential.
    pub fn with_credential_arc(mut self, credential: Arc<dyn Credential>) -> Self {
        self.credential = Some(credential);
        self
    }

    /// Use a region; its endpoints override endpoints configured via `with_endpoint`.
    pub fn with_region(mut self, region: Region) -> Self {
        self.region = Some(region);
        self
    }

    /// Configure a proxy URL.
    pub fn with_proxy_agent(mut self, proxy: impl Into<String>) -> Self {
        self.options.proxy = Some(proxy.into());
        self
    }

    /// Configure client options.
    pub fn with_options(mut self, options: ClientOptions) -> Self {
        self.options = options;
        self
    }

    /// Enable derived signing (V11-HMAC-SHA256) for the given service name. The credential
    /// must also be configured with a derived predicate to activate derived signing, matching
    /// the Node.js SDK.
    pub fn with_derived_auth_service_name(mut self, service_name: impl Into<String>) -> Self {
        self.derived_auth_service_name = Some(service_name.into());
        self
    }

    /// Build the client.
    pub fn build(mut self) -> Result<T, SdkError> {
        if let Some(region) = &self.region {
            self.endpoints = region.endpoints.clone();
        }
        if self.endpoints.is_empty() {
            return Err(SdkError::sdk_exception("Endpoints cannot be empty."));
        }

        let credential = match self.credential {
            Some(credential) => credential,
            None => credential_from_environment()?,
        };

        if let Some(service_name) = &self.derived_auth_service_name {
            if credential.is_basic_credentials() {
                credential.set_derived_auth_params(
                    service_name,
                    self.region.as_ref().map(|region| region.id.as_str()),
                );
            }
        }

        let http = build_http_client(&self.options)?;
        let hc_client = HcClient {
            inner: Arc::new(HcClientInner {
                http,
                endpoints: RwLock::new(self.endpoints),
                credential: Some(credential),
                region: self.region,
                options: self.options,
            }),
        };
        Ok((self.init)(hc_client))
    }
}

fn credential_from_environment() -> Result<Arc<dyn Credential>, SdkError> {
    let credential_type = std::env::var(env::CREDENTIAL_TYPE).unwrap_or_default();
    let ak = std::env::var(env::AK).ok();
    let sk = std::env::var(env::SK).ok();
    let security_token = std::env::var(env::SECURITY_TOKEN).ok();
    let iam_endpoint = std::env::var(env::IAM_ENDPOINT).ok();

    match credential_type.as_str() {
        "" | "BasicCredentials" => {
            let mut credential = BasicCredentials::default();
            if let Some(ak) = ak {
                credential = credential.with_ak(ak);
            }
            if let Some(sk) = sk {
                credential = credential.with_sk(sk);
            }
            if let Some(v) = std::env::var(env::PROJECT_ID).ok() {
                credential = credential.with_project_id(v);
            }
            if let Some(v) = security_token {
                credential = credential.with_security_token(v);
            }
            if let Some(v) = iam_endpoint {
                credential = credential.with_iam_endpoint(v);
            }
            if let Ok(v) = std::env::var(env::IDP_ID) {
                credential = credential.with_idp_id(v);
            }
            if let Ok(v) = std::env::var(env::ID_TOKEN_FILE) {
                credential = credential.with_id_token_file(v);
            }
            Ok(Arc::new(credential))
        }
        "GlobalCredentials" => {
            let mut credential = GlobalCredentials::default();
            if let Some(ak) = ak {
                credential = credential.with_ak(ak);
            }
            if let Some(sk) = sk {
                credential = credential.with_sk(sk);
            }
            if let Ok(v) = std::env::var(env::DOMAIN_ID) {
                credential = credential.with_domain_id(v);
            }
            if let Some(v) = security_token {
                credential = credential.with_security_token(v);
            }
            if let Some(v) = iam_endpoint {
                credential = credential.with_iam_endpoint(v);
            }
            if let Ok(v) = std::env::var(env::IDP_ID) {
                credential = credential.with_idp_id(v);
            }
            if let Ok(v) = std::env::var(env::ID_TOKEN_FILE) {
                credential = credential.with_id_token_file(v);
            }
            Ok(Arc::new(credential))
        }
        other => Err(SdkError::sdk_exception(format!(
            "Unsupported credential type `{other}`; expected BasicCredentials or GlobalCredentials"
        ))),
    }
}

fn build_http_client(options: &ClientOptions) -> Result<reqwest::Client, SdkError> {
    let mut default_headers = reqwest::header::HeaderMap::new();

    let user_agent = match &options.custom_user_agent {
        Some(custom) => format!("{DEFAULT_USER_AGENT_PREFIX}; {custom}"),
        None => default_user_agent(),
    };
    default_headers.insert(
        reqwest::header::USER_AGENT,
        HeaderValue::from_str(&user_agent)
            .map_err(|e| SdkError::sdk_exception(format!("Invalid user agent: {e}")))?,
    );
    default_headers.insert(
        reqwest::header::ACCEPT,
        HeaderValue::from_static("application/json"),
    );

    for (name, value) in &options.headers {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|e| SdkError::sdk_exception(format!("Invalid header name `{name}`: {e}")))?;
        let value = HeaderValue::from_str(value)
            .map_err(|e| SdkError::sdk_exception(format!("Invalid header value: {e}")))?;
        default_headers.insert(name, value);
    }

    let mut builder = reqwest::Client::builder().default_headers(default_headers);
    if let Some(proxy) = &options.proxy {
        builder = builder.proxy(
            reqwest::Proxy::all(proxy)
                .map_err(|e| SdkError::sdk_exception(format!("Invalid proxy `{proxy}`: {e}")))?,
        );
    }
    if let Some(timeout) = options.timeout {
        builder = builder.timeout(timeout);
    }
    if let Some(timeout) = options.connect_timeout {
        builder = builder.connect_timeout(timeout);
    }
    builder
        .build()
        .map_err(|e| SdkError::sdk_exception(format!("Failed to build HTTP client: {e}")))
}

const DEFAULT_USER_AGENT_PREFIX: &str = concat!("huaweicloud-usdk-rust/", env!("CARGO_PKG_VERSION"));

fn default_user_agent() -> String {
    format!(
        "{DEFAULT_USER_AGENT_PREFIX}; os/{}#{} rust/{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        env!("CARGO_PKG_VERSION")
    )
}

struct HcClientInner {
    http: reqwest::Client,
    endpoints: RwLock<Vec<String>>,
    credential: Option<Arc<dyn Credential>>,
    region: Option<Region>,
    options: ClientOptions,
}

/// Low-level Huawei Cloud client used by generated service clients.
///
/// `HcClient` is cheap to clone and safe to share between tasks.
#[derive(Clone)]
pub struct HcClient {
    inner: Arc<HcClientInner>,
}

/// Result of a raw JSON/value request used by internal helpers.
#[derive(Debug, Clone)]
pub struct ValueResponse {
    /// Parsed JSON value (an empty object when the body was empty).
    pub value: Value,
    /// HTTP status code.
    pub status_code: u16,
    /// Response headers, keyed by lower-case name.
    pub headers: Headers,
}

impl HcClient {
    /// Configured endpoints, in failover order.
    pub fn endpoints(&self) -> Vec<String> {
        self.inner.endpoints.read().unwrap().clone()
    }

    /// The region configured on the client, if any.
    pub fn region(&self) -> Option<&Region> {
        self.inner.region.as_ref()
    }

    /// Clone this client with different endpoints, keeping the credential and region.
    pub fn override_endpoints(&self, endpoints: Vec<String>) -> HcClient {
        HcClient {
            inner: Arc::new(HcClientInner {
                http: self.inner.http.clone(),
                endpoints: RwLock::new(endpoints),
                credential: self.inner.credential.clone(),
                region: None,
                options: self.inner.options.clone(),
            }),
        }
    }

    /// Clone this client with different endpoints and no credential.
    pub fn override_endpoints_without_credential(&self, endpoints: Vec<String>) -> HcClient {
        HcClient {
            inner: Arc::new(HcClientInner {
                http: self.inner.http.clone(),
                endpoints: RwLock::new(endpoints),
                credential: None,
                region: None,
                options: self.inner.options.clone(),
            }),
        }
    }

    /// Send a typed request and deserialize the response into `T`.
    ///
    /// Binary responses (`application/octet-stream`, `image/*`, `application/zip`) are
    /// returned as a default-constructed `T` whose `raw_body` is filled in through
    /// [`SdkResponse`], mirroring the Node.js `SdkStreamResponse` behaviour.
    pub async fn send_request<T>(&self, options: HttpRequestOptions) -> Result<T, SdkError>
    where
        T: SdkResponse + DeserializeOwned,
    {
        let request = self.prepare_request(options).await?;
        let response = self.execute_with_retry(request.clone()).await?;
        let status = response.status;

        if status >= 400 {
            return Err(self.http_error(&response));
        }

        let content_type = header_get(&response.headers, "content-type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if content_type.contains("application/octet-stream")
            || content_type.contains("image")
            || content_type.contains("application/zip")
        {
            let mut result = T::default();
            result.set_http_status_code(status);
            result.set_raw_body(response.body);
            return Ok(result);
        }

        let mut value = parse_json_or_empty(&response.body);
        if let Value::Object(ref mut map) = value {
            let mut response_headers = request.response_headers.clone();
            response_headers.sort_by_key(|s| s.to_ascii_lowercase());
            response_headers.dedup_by_key(|s| s.to_ascii_lowercase());
            for item in response_headers {
                if item.is_empty() {
                    continue;
                }
                if !map.contains_key(&item) {
                    if let Some(header_value) = header_get(&response.headers, &item) {
                        map.insert(item.clone(), Value::String(header_value.to_string()));
                    }
                }
            }
        }

        let mut result: T = serde_json::from_value(value)?;
        result.set_http_status_code(status);
        Ok(result)
    }

    /// Send a request and return its parsed JSON value plus status and response headers.
    /// Used by the IAM helper and by generated clients that need response metadata.
    pub async fn send_request_value(&self, options: HttpRequestOptions) -> Result<ValueResponse, SdkError> {
        let request = self.prepare_request(options).await?;
        let response = self.execute_with_retry(request).await?;
        let status = response.status;
        if status >= 400 {
            return Err(self.http_error(&response));
        }
        let value = parse_json_or_empty(&response.body);
        Ok(ValueResponse {
            value,
            status_code: status,
            headers: response.headers,
        })
    }

    async fn prepare_request(&self, options: HttpRequestOptions) -> Result<HttpRequest, SdkError> {
        let endpoint = {
            let endpoints = self.inner.endpoints.read().unwrap();
            endpoints
                .first()
                .cloned()
                .ok_or_else(|| SdkError::sdk_exception("Endpoints cannot be empty."))?
        };

        if let Some(region) = &self.inner.region {
            if let Some(credential) = &self.inner.credential {
                credential.process_auth_params(self, &region.id).await?;
            }
        }

        let mut path = substitute_path(&options.url, &options.path_params);
        if path.is_empty() {
            path = "/".to_string();
        }

        let mut headers: Headers = BTreeMap::new();
        for (name, value) in options.headers {
            headers.insert(name.to_ascii_lowercase(), value);
        }

        // HcClient in the Node.js SDK removes a generated `Content-Type` header and sets the
        // canonical content type from the operation metadata.
        header_remove(&mut headers, "content-type");
        if let Some(ct) = &options.content_type {
            let normalized = if ct.to_ascii_lowercase().contains("application/json") {
                "application/json".to_string()
            } else {
                ct.clone()
            };
            headers.insert("content-type".to_string(), normalized);
        }

        let body = sanitize_body(options.method.as_str(), options.data);

        let request = HttpRequest {
            method: options.method.to_ascii_uppercase(),
            endpoint,
            path,
            query_params: options.query_params,
            headers,
            body,
            response_headers: options.response_headers,
        };

        match &self.inner.credential {
            Some(credential) => credential.process_auth_request(self, request).await,
            None => Ok(request),
        }
    }

    async fn execute_with_retry(&self, mut request: HttpRequest) -> Result<HttpResponse, SdkError> {
        let result = self.execute_once(&request).await;
        let retryable = match &result {
            Ok(response) => response.status == 504,
            Err(SdkError::Http(error)) => {
                error.is_timeout() || error.is_connect() || error.is_request()
            }
            Err(_) => false,
        };
        let endpoints = self.inner.endpoints.read().unwrap().clone();
        if retryable && endpoints.len() > 1 {
            let backup = endpoints[1].clone();
            request.endpoint = backup.clone();
            if let Some(host) = endpoint_host(&backup) {
                request.headers.insert("host".to_string(), host);
            }
            header_remove(&mut request.headers, "authorization");
            header_remove(&mut request.headers, "user-agent");
            if let Some(credential) = &self.inner.credential {
                credential.sign_request(&mut request)?;
            }
            let result = self.execute_once(&request).await;
            if result.is_ok() {
                let mut order = endpoints;
                order.swap(0, 1);
                if let Ok(mut endpoints_guard) = self.inner.endpoints.write() {
                    *endpoints_guard = order;
                }
            }
            return result;
        }
        result
    }

    async fn execute_once(&self, request: &HttpRequest) -> Result<HttpResponse, SdkError> {
        let mut url = request.endpoint.trim_end_matches('/').to_string();
        let mut path = request.path.clone();
        if !path.starts_with('/') {
            path.insert(0, '/');
        }
        // Mirror DefaultHttpClient.stripTrailingSlash on the request url.
        if path.len() > 1 && path.ends_with('/') {
            path.pop();
        }
        if path == "/" {
            if !request.endpoint.ends_with('/') {
                url.push('/');
            } else {
                url = request.endpoint.clone();
            }
        } else {
            url.push_str(&path);
        }
        if !request.query_params.is_empty() {
            url.push('?');
            url.push_str(&encode_query(&request.query_params));
        }

        let method = Method::from_bytes(request.method.as_bytes())
            .map_err(|e| SdkError::sdk_exception(format!("Invalid HTTP method: {e}")))?;

        // Build request headers. Content-Type for multipart is removed here and supplied by
        // reqwest with the generated boundary.
        let is_multipart = request
            .headers
            .get("content-type")
            .map(|ct| ct.to_ascii_lowercase().contains("multipart/form-data"))
            .unwrap_or(false);
        let mut header_map = reqwest::header::HeaderMap::new();
        for (name, value) in &request.headers {
            if is_multipart && name.eq_ignore_ascii_case("content-type") {
                continue;
            }
            let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|e| {
                SdkError::sdk_exception(format!("Invalid header name `{name}`: {e}"))
            })?;
            let header_value = HeaderValue::from_str(value)
                .map_err(|e| SdkError::sdk_exception(format!("Invalid header value: {e}")))?;
            header_map.insert(header_name, header_value);
        }

        let mut builder = self.inner.http.request(method, &url);
        builder = builder.headers(header_map);

        match &request.body {
            None => {}
            Some(RequestBody::Json(value)) => {
                let bytes = serde_json::to_vec(value)?;
                builder = builder.body(bytes);
            }
            Some(RequestBody::Raw { data, content_type }) => {
                if let Some(ct) = content_type {
                    builder = builder.header(CONTENT_TYPE, ct);
                }
                builder = builder.body(data.clone());
            }
            Some(RequestBody::Form(parts)) => {
                if is_multipart {
                    let mut form = reqwest::multipart::Form::new();
                    for (name, value) in parts {
                        form = append_multipart(form, name, value)?;
                    }
                    builder = builder.multipart(form);
                } else {
                    let body = encode_urlencoded(parts)?;
                    builder = builder.body(body);
                }
            }
        }

        let response = builder.send().await?;
        let status = response.status().as_u16();
        let mut headers = Headers::new();
        for (name, value) in response.headers() {
            if let Ok(value) = value.to_str() {
                headers.insert(name.as_str().to_ascii_lowercase(), value.to_string());
            }
        }
        let bytes = response.bytes().await?.to_vec();
        Ok(HttpResponse {
            status,
            headers,
            body: bytes,
        })
    }

    fn http_error(&self, response: &HttpResponse) -> SdkError {
        let data: Option<Value> = serde_json::from_slice(&response.body).ok();
        let fallback = format!("Request failed with status code {}", response.status);
        let request_id = header_get(&response.headers, "x-request-id").map(ToOwned::to_owned);
        general_exception(
            response.status,
            data.as_ref(),
            Some(&fallback),
            request_id,
        )
    }
}

fn append_multipart(
    mut form: reqwest::multipart::Form,
    name: &str,
    value: &FormValue,
) -> Result<reqwest::multipart::Form, SdkError> {
    match value {
        FormValue::Text(text) => {
            form = form.text(name.to_string(), text.clone());
        }
        FormValue::Bytes(data) => {
            form = form.part(name.to_string(), reqwest::multipart::Part::bytes(data.clone()));
        }
        FormValue::File {
            data,
            filename,
            content_type,
        } => {
            let mut part = reqwest::multipart::Part::bytes(data.clone());
            if let Some(filename) = filename {
                part = part.file_name(filename.clone());
            }
            if let Some(content_type) = content_type {
                part = part
                    .mime_str(content_type)
                    .map_err(|e| SdkError::sdk_exception(format!("Invalid multipart MIME type: {e}")))?;
            }
            form = form.part(name.to_string(), part);
        }
        FormValue::Parts(parts) => {
            for part in parts {
                form = append_multipart(form, name, part)?;
            }
        }
    }
    Ok(form)
}

fn sanitize_body(method: &str, data: Option<RequestBody>) -> Option<RequestBody> {
    let data = data?;
    if method.eq_ignore_ascii_case("DELETE") {
        let empty = match &data {
            RequestBody::Json(Value::Object(map)) => map.is_empty(),
            RequestBody::Json(Value::Array(items)) => items.is_empty(),
            RequestBody::Json(Value::String(s)) => s.is_empty(),
            RequestBody::Json(Value::Null) => true,
            RequestBody::Form(parts) => parts.is_empty(),
            RequestBody::Raw { data, .. } => data.is_empty(),
            _ => false,
        };
        if empty {
            return None;
        }
    }
    Some(data)
}

fn parse_json_or_empty(body: &[u8]) -> Value {
    if body.is_empty() {
        return json!({});
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(value @ Value::Object(_)) | Ok(value @ Value::Array(_)) => value,
        _ => json!({}),
    }
}

fn endpoint_host(endpoint: &str) -> Option<String> {
    let url = url::Url::parse(endpoint).ok()?;
    let mut host = url.host_str()?.to_string();
    if let Some(port) = url.port() {
        host.push(':');
        host.push_str(&port.to_string());
    }
    Some(host)
}

/// Hash helper re-exported for generated tests.
pub fn sha256(data: &[u8]) -> String {
    sha256_hex(data)
}
