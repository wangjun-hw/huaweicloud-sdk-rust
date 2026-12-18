#![cfg(feature = "vpc")]
//! End-to-end test of a generated service client against a local mock endpoint.

use std::collections::BTreeMap;

use huaweicloud_sdk_rust::core::BasicCredentials;
use huaweicloud_sdk_rust::vpc::{ListVpcsRequest, ShowVpcRequest, VpcClient};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn spawn_mock<F>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(String, BTreeMap<String, String>) + Send + Sync + 'static,
{
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = std::sync::Arc::new(handler);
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
                    if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos;
                        break;
                    }
                }
                let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                let mut lines = header_text.split("\r\n");
                let request_line = lines.next().unwrap_or_default();
                let target = request_line.split_whitespace().nth(1).unwrap_or_default().to_string();
                let mut headers = BTreeMap::new();
                for line in lines {
                    if let Some((name, value)) = line.split_once(':') {
                        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                    }
                }
                handler(target, headers);
                let body = br#"{"vpcs":[{"id":"vpc-1","name":"demo","cidr":"192.168.0.0/16"}]}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nx-request-id: req-vpc\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.write_all(body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn generated_vpc_client_round_trip() {
    let (endpoint, server) = spawn_mock(|target, headers| {
        assert_eq!(target, "/v1/project-1/vpcs?limit=10");
        assert_eq!(
            headers.get("x-project-id").map(String::as_str),
            Some("project-1")
        );
        assert!(headers
            .get("authorization")
            .unwrap()
            .starts_with("SDK-HMAC-SHA256 Access=AK,"));
        assert_eq!(headers.get("x-sdk-date").is_some(), true);
    });
    let client = VpcClient::new_builder()
        .with_credential(BasicCredentials::new("AK", "SK").with_project_id("project-1"))
        .with_endpoint(&endpoint)
        .build()
        .unwrap();
    let response = client
        .list_vpcs(ListVpcsRequest::new().with_limit(10.0))
        .await
        .unwrap();
    assert_eq!(response.http_status_code, Some(200));
    let vpcs = response.vpcs.as_ref().unwrap();
    assert_eq!(vpcs.len(), 1);
    assert_eq!(vpcs[0].id.as_deref(), Some("vpc-1"));
    assert_eq!(vpcs[0].name.as_deref(), Some("demo"));
    server.abort();

    let error = client.show_vpc(ShowVpcRequest::new()).await.unwrap_err();
    assert!(matches!(
        error,
        huaweicloud_sdk_rust::core::SdkError::MissingParameter(_)
    ));
}
