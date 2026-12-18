//! End-to-end tests for the core runtime using a local mock HTTP server.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use huaweicloud_sdk_core::{
    BasicCredentials, ClientBuilder, HcClient, HttpRequestOptions, Region, RequestBody,
    SdkError, SdkResponse,
};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
struct MockRequest {
    method: String,
    target: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

#[derive(Debug, Clone)]
struct MockResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockResponse {
    fn json(body: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.as_bytes().to_vec(),
        }
    }
}

fn spawn_mock<F>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(MockRequest) -> MockResponse + Send + Sync + 'static,
{
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    let handle = tokio::spawn(async move {
        let listener = TcpListener::from_std(listener).unwrap();
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                let header_end;
                loop {
                    let n = match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => n,
                    };
                    buffer.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = find_subslice(&buffer, b"\r\n\r\n") {
                        header_end = pos;
                        break;
                    }
                }
                let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                let mut lines = header_text.split("\r\n");
                let request_line = lines.next().unwrap_or_default();
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_string();
                let target = parts.next().unwrap_or_default().to_string();
                let mut headers = BTreeMap::new();
                for line in lines {
                    if let Some((name, value)) = line.split_once(':') {
                        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                    }
                }
                let content_length: usize = headers
                    .get("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let body_start = header_end + 4;
                while buffer.len() < body_start + content_length {
                    let n = match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buffer.extend_from_slice(&chunk[..n]);
                }
                let body = buffer[body_start..(body_start + content_length).min(buffer.len())].to_vec();
                let response = handler(MockRequest { method, target, headers, body });
                let reason = match response.status {
                    200 => "OK",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    504 => "Gateway Timeout",
                    _ => "Status",
                };
                let mut out = format!("HTTP/1.1 {} {}\r\n", response.status, reason);
                for (name, value) in &response.headers {
                    out.push_str(&format!("{name}: {value}\r\n"));
                }
                out.push_str(&format!(
                    "content-length: {}\r\nconnection: close\r\n\r\n",
                    response.body.len()
                ));
                let _ = stream.write_all(out.as_bytes()).await;
                let _ = stream.write_all(&response.body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (format!("http://{addr}"), handle)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[derive(Debug, Default, Deserialize)]
struct TestResponse {
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "X-Request-Id", default)]
    x_request_id: Option<String>,
    #[serde(skip)]
    http_status_code: Option<u16>,
    #[serde(skip)]
    raw_body: Option<Vec<u8>>,
}

impl SdkResponse for TestResponse {
    fn http_status_code(&self) -> Option<u16> {
        self.http_status_code
    }
    fn set_http_status_code(&mut self, status_code: u16) {
        self.http_status_code = Some(status_code);
    }
    fn raw_body(&self) -> Option<&[u8]> {
        self.raw_body.as_deref()
    }
    fn set_raw_body(&mut self, data: Vec<u8>) {
        self.raw_body = Some(data);
    }
}

fn build_client(endpoint: &str, credential: BasicCredentials) -> HcClient {
    ClientBuilder::new(|hc| hc)
        .with_credential(credential)
        .with_endpoint(endpoint)
        .build()
        .unwrap()
}

fn get_options(url: &str) -> HttpRequestOptions {
    HttpRequestOptions {
        method: "GET".into(),
        url: url.into(),
        content_type: Some("application/json".into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn sends_signed_request_and_copies_response_headers() {
    let (endpoint, server) = spawn_mock(|request| {
        assert_eq!(request.method, "GET");
        assert_eq!(request.target, "/v1/project-1/vpcs?limit=1");
        assert_eq!(request.headers.get("x-project-id").map(String::as_str), Some("project-1"));
        let auth = request.headers.get("authorization").expect("authorization header");
        assert!(auth.starts_with("SDK-HMAC-SHA256 Access=AK, SignedHeaders="));
        assert!(auth.contains("Signature="));
        assert!(request.headers.contains_key("x-sdk-date"));
        assert!(request.headers.get("host").unwrap().starts_with("127.0.0.1:"));
        MockResponse {
            status: 200,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("X-Request-Id".into(), "req-123".into()),
            ],
            body: br#"{"id":"abc"}"#.to_vec(),
        }
    });
    let client = build_client(
        &endpoint,
        BasicCredentials::new("AK", "SK").with_project_id("project-1"),
    );
    let mut options = get_options("/v1/{project_id}/vpcs");
    options.query_params.push(("limit".into(), "1".into()));
    options.response_headers.push("X-Request-Id".into());
    let response: TestResponse = client.send_request(options).await.unwrap();
    assert_eq!(response.id.as_deref(), Some("abc"));
    assert_eq!(response.x_request_id.as_deref(), Some("req-123"));
    assert_eq!(response.http_status_code, Some(200));
    assert!(response.raw_body.is_none());
    server.abort();
}


#[tokio::test]
async fn sends_json_body_and_unsigned_payload_for_non_json() {
    let (endpoint, server) = spawn_mock(|request| {
        assert_eq!(request.method, "POST");
        assert_eq!(request.target, "/v1/items");
        assert_eq!(
            request.headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["name"], "demo");
        MockResponse::json(r#"{"id":"item-1"}"#)
    });
    let client = build_client(
        &endpoint,
        BasicCredentials::new("AK", "SK").with_project_id("project-1"),
    );
    let mut options = get_options("/v1/items");
    options.method = "POST".into();
    options.data = Some(RequestBody::Json(serde_json::json!({"name": "demo"})));
    let response: TestResponse = client.send_request(options).await.unwrap();
    assert_eq!(response.id.as_deref(), Some("item-1"));
    server.abort();

    // Non-JSON requests carry the UNSIGNED-PAYLOAD marker.
    let (endpoint, server) = spawn_mock(|request| {
        assert_eq!(
            request.headers.get("x-sdk-content-sha256").map(String::as_str),
            Some("UNSIGNED-PAYLOAD")
        );
        assert!(request
            .headers
            .get("authorization")
            .unwrap()
            .contains("x-sdk-content-sha256"));
        MockResponse::json(r#"{}"#)
    });
    let client = build_client(
        &endpoint,
        BasicCredentials::new("AK", "SK").with_project_id("project-1"),
    );
    let mut options = get_options("/v1/upload");
    options.method = "POST".into();
    options.content_type = Some("application/octet-stream".into());
    options.data = Some(RequestBody::Raw {
        data: b"binary".to_vec(),
        content_type: None,
    });
    let _: TestResponse = client.send_request(options).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn maps_service_errors_to_exception_types() {
    let (endpoint, server) = spawn_mock(|_| MockResponse {
        status: 404,
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("x-request-id".into(), "req-err".into()),
        ],
        body: br#"{"error":{"code":"NotFound","message":"resource missing"}}"#.to_vec(),
    });
    let client = build_client(
        &endpoint,
        BasicCredentials::new("AK", "SK").with_project_id("project-1"),
    );
    let error = client
        .send_request_value(get_options("/v1/missing"))
        .await
        .unwrap_err();
    let service = error.service_error().expect("service error");
    assert!(matches!(error, SdkError::ClientRequest(_)));
    assert_eq!(service.http_status_code, Some(404));
    assert_eq!(service.error_code.as_deref(), Some("NotFound"));
    assert_eq!(service.error_msg.as_deref(), Some("resource missing"));
    assert_eq!(service.request_id.as_deref(), Some("req-err"));
    server.abort();
}

#[tokio::test]
async fn binary_response_is_exposed_through_sdk_response() {
    let (endpoint, server) = spawn_mock(|_| MockResponse {
        status: 200,
        headers: vec![("content-type".into(), "application/octet-stream".into())],
        body: vec![1, 2, 3, 4],
    });
    let client = build_client(
        &endpoint,
        BasicCredentials::new("AK", "SK").with_project_id("project-1"),
    );
    let response: TestResponse = client.send_request(get_options("/v1/blob")).await.unwrap();
    assert_eq!(response.http_status_code, Some(200));
    assert_eq!(response.raw_body(), Some(&[1u8, 2, 3, 4][..]));
    assert_eq!(response.id, None);
    server.abort();
}

#[tokio::test]
async fn resolves_project_id_from_iam() {
    let (endpoint, server) = spawn_mock(|request| {
        if request.target.starts_with("/v3/projects") {
            assert_eq!(request.method, "GET");
            assert_eq!(
                request.target,
                "/v3/projects?name=cn-north-4"
            );
            // IAM discovery requests are signed with AK/SK but have no project header yet.
            assert!(request.headers.contains_key("authorization"));
            assert!(!request.headers.contains_key("x-project-id"));
            MockResponse::json(r#"{"projects":[{"id":"auto-project"}]}"#)
        } else {
            assert_eq!(request.target, "/v1/auto-project/vpcs");
            assert_eq!(
                request.headers.get("x-project-id").map(String::as_str),
                Some("auto-project")
            );
            MockResponse::json(r#"{"ok":true}"#)
        }
    });
    let credential = BasicCredentials::new("AK-IAM-TEST", "SK")
        .with_iam_endpoint(endpoint.clone());
    let region = Region::new("cn-north-4", [endpoint.clone()]);
    let client = ClientBuilder::new(|hc| hc)
        .with_credential(credential)
        .with_region(region)
        .build()
        .unwrap();
    let mut options = get_options("/v1/{project_id}/vpcs");
    options.method = "GET".into();
    let response = client.send_request_value(options).await.unwrap();
    assert_eq!(response.value["ok"], true);
    server.abort();
}

#[tokio::test]
async fn retries_on_backup_endpoint_and_swaps_endpoints() {
    let primary_hits = Arc::new(AtomicUsize::new(0));
    let backup_hits = Arc::new(AtomicUsize::new(0));
    let p = primary_hits.clone();
    let (primary, primary_server) = spawn_mock(move |_| {
        p.fetch_add(1, Ordering::SeqCst);
        MockResponse {
            status: 504,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"error":{"code":"GatewayTimeout","message":"timeout"}}"#.to_vec(),
        }
    });
    let b = backup_hits.clone();
    let (backup, backup_server) = spawn_mock(move |request| {
        b.fetch_add(1, Ordering::SeqCst);
        assert!(request.headers.get("host").unwrap().starts_with("127.0.0.1:"));
        assert!(request.headers.contains_key("authorization"));
        assert!(request.headers.contains_key("x-sdk-date"));
        MockResponse::json(r#"{"ok":true}"#)
    });
    let client = ClientBuilder::new(|hc| hc)
        .with_credential(BasicCredentials::new("AK-RETRY", "SK").with_project_id("project-1"))
        .with_endpoints([primary.clone(), backup.clone()])
        .build()
        .unwrap();
    let response = client
        .send_request_value(get_options("/v1/projected"))
        .await
        .unwrap();
    assert_eq!(response.value["ok"], true);
    assert_eq!(primary_hits.load(Ordering::SeqCst), 1);
    assert_eq!(backup_hits.load(Ordering::SeqCst), 1);
    assert_eq!(client.endpoints()[0], backup);
    primary_server.abort();
    backup_server.abort();
}
