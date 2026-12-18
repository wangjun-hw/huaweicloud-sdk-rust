# Huawei Cloud SDK for Rust

This repository is a Rust rewrite of the Huawei Cloud Node.js SDK v3
(`huaweicloud-sdk-nodejs-v3`, version 3.1.226). It contains:

- `huaweicloud-sdk-core` – credentials, AKSK signing, IAM project/domain discovery,
  OIDC federation, HTTP transport, retries and error handling.
- `services/<service>` – one crate per Node.js service package. Every generated crate is
  named `huaweicloud-sdk-<service>` and mirrors the service package's Node.js API versions
  (`v1`, `v2`, ...), models and client methods.
- The root crate `huaweicloud-sdk-rust` – a facade that re-exports service crates behind
  Cargo features (`vpc`, `ecs`, ...), plus a `full` feature for all services.

## Coverage

| Item | Count |
| --- | --- |
| Services | 133 |
| API versions | 159 |
| Models | 47,263 |
| Enums | 7,809 |
| Clients | 160 |
| Client methods | 13,613 |

All service crates are generated from the Node.js TypeScript sources by
[`tools/generate.mjs`](tools/generate.mjs). See [PORTING.md](PORTING.md) for the exact
mapping rules and intentional differences.

## Quick start

Add the facade crate with the services you need, or depend on a service crate directly:

```toml
[dependencies]
huaweicloud-sdk-rust = { path = "../huaweicloud-sdk-rust", features = ["vpc"] }
huaweicloud-sdk-core = { path = "../huaweicloud-sdk-core" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use huaweicloud_sdk_core::BasicCredentials;
use huaweicloud_sdk_rust::vpc::{ListVpcsRequest, VpcClient};

#[tokio::main]
async fn main() -> Result<(), huaweicloud_sdk_core::SdkError> {
    let ak = std::env::var("HUAWEICLOUD_SDK_AK").expect("AK");
    let sk = std::env::var("HUAWEICLOUD_SDK_SK").expect("SK");
    let project_id = std::env::var("HUAWEICLOUD_SDK_PROJECT_ID").expect("project id");

    let client = VpcClient::new_builder()
        .with_credential(BasicCredentials::new(ak, sk).with_project_id(project_id))
        .with_endpoint("https://vpc.cn-north-4.myhuaweicloud.com")
        .build()?;

    let request = ListVpcsRequest::new().with_limit(10.0);
    let response = client.list_vpcs(request).await?;
    println!("{response:#?}");
    Ok(())
}
```

Or depend on a single service without the facade:

```toml
[dependencies]
huaweicloud-sdk-vpc = { path = "../huaweicloud-sdk-rust/services/vpc" }
```

```rust
use huaweicloud_sdk_vpc::{ListVpcsRequest, VpcClient};
```

### Client configuration

Generated clients expose the same configuration surface as the Node.js
`ClientBuilder`:

```rust
use huaweicloud_sdk_vpc::{VpcClient, VpcRegion};

let client = VpcClient::new_builder()
    .with_credential(credentials)          // BasicCredentials or GlobalCredentials
    .with_region(VpcRegion::cn_north_4())  // Region helpers are generated per service
    .with_endpoint("https://...")          // or an explicit endpoint (or an endpoint list)
    .with_endpoints(["https://primary", "https://backup"])
    .with_proxy_agent("http://127.0.0.1:8080")
    .with_options(
        huaweicloud_sdk_core::ClientOptions::new()
            .with_timeout(std::time::Duration::from_secs(60))
            .with_custom_user_agent("my-app"),
    )
    .build()?;
```

- If a region is set, its endpoints are used; otherwise the endpoint(s) configured with
  `with_endpoint` / `with_endpoints`.
- If no credential is supplied, credentials are read from `HUAWEICLOUD_SDK_AK`,
  `HUAWEICLOUD_SDK_SK`, `HUAWEICLOUD_SDK_PROJECT_ID` / `HUAWEICLOUD_SDK_DOMAIN_ID`,
  `HUAWEICLOUD_SDK_TYPE` (`BasicCredentials` by default or `GlobalCredentials`), and the
  optional `HUAWEICLOUD_SDK_SECURITY_TOKEN`, `HUAWEICLOUD_SDK_IAM_ENDPOINT`,
  `HUAWEICLOUD_SDK_IDP_ID`, `HUAWEICLOUD_SDK_ID_TOKEN_FILE` variables.
- `GlobalCredentials` uses `X-Domain-Id`; `BasicCredentials` uses `X-Project-Id`.
- When a project/domain id is not configured and a region is set, it is looked up through
  IAM (including automatic project creation when needed), matching the Node.js SDK.

### Requests and responses

Request and response models are Rust structs with public `Option<T>` fields, `Default`,
`new()` and `with_*` builder methods. Field names are snake_case; the original wire name
is carried by `#[serde(rename = "...")]`. Direct model fields are boxed
(`Option<Box<Model>>`), while `with_*` methods accept the model itself through `Into`, so
recursive models are supported transparently:

```rust
let request = CreateServersRequest::new().with_body(
    CreateServersRequestBody::new().with_server(server),
);
```

Response models also expose:

- `http_status_code: Option<u16>` (same as `httpStatusCode` in Node.js),
- `raw_body: Option<Vec<u8>>` for binary responses (`application/octet-stream`,
  `image/*`, `application/zip`). The Node.js SDK returns an `SdkStreamResponse` for these
  responses; in Rust the default-constructed response model carries the bytes in
  `raw_body`.
- Headers requested by an operation (for example `X-Request-Id`) are copied into the
  response JSON object before deserialization, just like the Node.js SDK.

### Errors

`SdkError` mirrors the Node.js exception hierarchy and exposes the same fields through
`service_error()`:

- `SdkError::ClientRequest(ServiceResponseException)` – 4xx, Node.js
  `ClientRequestException`
- `SdkError::ServerResponse(ServiceResponseException)` – 5xx, Node.js
  `ServerResponseException`
- `SdkError::ServiceResponse(ServiceResponseException)` – other service failures
- `SdkError::MissingParameter`, `SdkError::SdkException`, `SdkError::Http`, ...

```rust
match client.list_vpcs(request).await {
    Ok(response) => println!("{response:#?}"),
    Err(error) if error.status_code() == Some(404) => {
        eprintln!("not found: {:?}", error.error_code());
    }
    Err(error) => eprintln!("request failed: {error}"),
}
```

### Signing and transport

- AKSK signing (`SDK-HMAC-SHA256`) and derived signing (`V11-HMAC-SHA256`) are implemented
  in `huaweicloud-sdk-core::auth`, including HKDF-SHA256 key derivation.
- Requests with non-JSON content types are signed with
  `X-Sdk-Content-Sha256: UNSIGNED-PAYLOAD`, matching the Node.js SDK.
- Multipart and `application/x-www-form-urlencoded` request bodies are supported. For
  multipart file fields, use `sdk_core::FormValue` (`FormValue::file`,
  `FormValue::from_path`, `FormValue::bytes`).
- If multiple endpoints are configured, failed connections/timeouts and HTTP 504 responses
  are retried once against the second endpoint, then the endpoint order is swapped, like
  the Node.js `DefaultHttpClient`.
- Uploads and downloads use `reqwest` with `native-tls` (SChannel on Windows, OpenSSL on
  Linux). Async APIs are `async fn`; there is no callback API.

## Repository layout

```
Cargo.toml                     # workspace + facade crate
huaweicloud-sdk-core/          # hand-written runtime
services/<service>/            # generated service crates
  Cargo.toml
  src/lib.rs                   # re-exports the default API version
  src/v1/{mod.rs,model.rs,client.rs,region.rs}
tools/generate.mjs             # TypeScript -> Rust generator
tools/generation-report.json   # generator statistics and issues
PORTING.md                     # mapping rules and known differences
```

A service crate re-exports the version that the Node.js package root exports by default
(usually the first version) and also exposes every version as a module, e.g.
`use huaweicloud_sdk_iam::v3::...` or `use huaweicloud_sdk_iam::v5::...`.

## Development

The crates are generated; edit the generator and regenerate instead of editing generated
files by hand:

```bash
node tools/generate.mjs             # all services
node tools/generate.mjs vpc ecs     # only selected services
```

Generate with Node.js 18+ (the generator uses the TypeScript compiler API installed in
`tools/node_modules`). Then run the core tests:

```bash
cargo test -p huaweicloud-sdk-core
```

To build a generated service:

```bash
cargo check -p huaweicloud-sdk-vpc
# or through the facade:
cargo check -p huaweicloud-sdk-rust --features vpc
```

Run the generated-client end-to-end test with the VPC feature enabled:

```bash
cargo test -p huaweicloud-sdk-rust --features vpc --test generated_vpc
```

The root crate does not enable services by default, so `cargo check` at the workspace root
stays fast. Use `cargo check --workspace` (or `--features full` on the root crate) to check
all service crates.

> On Windows, the default Rust GNU toolchain was not able to build TLS dependencies in the
> development environment used for this port; the MSVC toolchain (`stable-x86_64-pc-windows-msvc`)
> and the Visual Studio C++ build tools were used for verification. The crates themselves
> have no platform-specific code and use `native-tls`, so the usual Rust toolchains work.

## License

Apache-2.0, following the Node.js SDK.
