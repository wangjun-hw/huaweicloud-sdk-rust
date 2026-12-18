# Porting notes: Node.js SDK v3 → Rust

This document describes how `huaweicloud-sdk-rust` is generated from
`huaweicloud-sdk-nodejs-v3` (version 3.1.226) and lists the intentional differences.

## Source layout mapping

| Node.js | Rust |
| --- | --- |
| `core/` (`@huaweicloud/huaweicloud-sdk-core`) | `huaweicloud-sdk-core/` (hand-written) |
| `services/<svc>/` (`@huaweicloud/huaweicloud-sdk-<svc>`) | `services/<svc>/` (`huaweicloud-sdk-<svc>`) |
| `services/<svc>/vN/<Svc>Client.ts` | `services/<svc>/src/vN/client.rs` |
| `services/<svc>/vN/model/*.ts` | `services/<svc>/src/vN/model.rs` |
| `services/<svc>/vN/<Svc>Region.ts` | `services/<svc>/src/vN/region.rs` |
| `services/<svc>/vN/public-api.ts` | `services/<svc>/src/vN/mod.rs` |
| `services/<svc>/huaweicloud-sdk-<svc>.ts` | `services/<svc>/src/lib.rs` |

A service crate re-exports the version that the Node.js package root exports by default
(`pub use vN::*;`) and exposes every API version as a public module (`v1`, `v2`, ...).
The root `huaweicloud-sdk-rust` crate re-exports service crates behind features named
after the service.

## Naming

- Type names (clients, models, enums) keep their TypeScript PascalCase name.
- Client methods, model fields, region helper functions and module names are converted to
  snake_case.
  - `listVpcs` → `list_vpcs`
  - `enterpriseProjectId` / `enterprise_project_id` → `enterprise_project_id`
- Rust keywords are avoided: a field named `type` becomes `type_`, while its builder
  method is still `with_type`. Wire names are always preserved by `#[serde(rename)]`.
- Generated type names that would shadow Rust prelude names get a `Model` suffix (for
  example TypeScript class `Result` becomes `ResultModel`). Enums whose names collide with
  a class get an `_Enum` suffix.
- Region constants (`VpcRegion.CN_NORTH_4`) become functions: `VpcRegion::cn_north_4()`;
  `VpcRegion::value_of("cn-north-4")` is also available.

## Models

- Every TypeScript model class becomes a Rust struct with public `Option<T>` fields and
  derives `Debug, Clone, Default, Serialize, Deserialize`. Missing fields deserialize as
  `None`; `None` fields are omitted when serializing, matching `JSON.stringify` behaviour
  for undefined fields.
- The Node.js constructor and `withX` methods become `new()` and `with_x` builder methods.
  `with_x` accepts `impl Into<T>`, so both owned values and `&str` work for strings.
- Direct fields whose type is another model are boxed: `Option<Box<Model>>`. This breaks
  recursive model definitions (for example `workspace`'s self-referential
  `UserGroupInfo`). `with_x(Model)` still works because `Box<T>: From<T>`.
  `Vec<Model>` and `HashMap<String, Model>` are not boxed.
- Type mapping:

  | TypeScript | Rust |
  | --- | --- |
  | `string` | `String` |
  | `number` | `f64` |
  | `boolean` | `bool` |
  | `Array<T>` | `Vec<T>` |
  | `{ [key: string]: T }` | `std::collections::HashMap<String, T>` |
  | class `Foo` | `Foo` |
  | string enum (or `Enum \| string`) | `String` |
  | numeric enum | `f64` |
  | `object`, `any` in non-form position, unresolved/union types | `serde_json::Value` |
  | `any` in the 76 multipart file fields | `sdk_core::FormValue` |

- TypeScript enums are emitted as Rust enums so their constants remain discoverable.
  Enum-typed model fields are deliberately widened to `String` (string enums) or `f64`
  (numeric enums), allowing the service to add new enum values without breaking
  deserialization. String enums implement `as_str`, `Display` and `From<Enum> for String`;
  numeric enums implement `as_f64` and `From<Enum> for f64`, so `with_x` accepts enum
  variants directly.
- `number` maps to `f64` because the Node.js sources do not distinguish integer and
  floating-point APIs. Query/header conversion formats integral values without a trailing
  `.0`, matching JavaScript.
- Two upstream generator bugs are handled: `GeipClient.listAccessSites` and
  `GeipClient.listGeipPools` reference a `name` request property that does not exist in
  `ListAccessSitesRequest` / `ListGeipPoolsRequest`. The generator adds the missing
  property as `serde_json::Value` and records a warning; the methods remain callable.
- Responses extend `SdkResponse`. The Rust model carries `http_status_code` and
  `raw_body` (both `#[serde(skip)]`) plus an implementation of `sdk_core::SdkResponse`.
  For binary content types (`application/octet-stream`, `image/*`, `application/zip`) the
  bytes are available in `raw_body`; Node.js returns an `SdkStreamResponse` instead.

## Clients

- `XxxClient.newBuilder().withCredential(...).withRegion(...).build()` becomes:

  ```rust
  XxxClient::new_builder()
      .with_credential(credential)
      .with_region(region)
      .build()?
  ```

  `builder()` is an alias; `from_hc_client(HcClient)` wraps an existing runtime client.
  Builder customisation found in the Node.js `newBuilder` method is preserved; for
  example `IotDAClient::new_builder()` calls
  `with_derived_auth_service_name("iotdm")`, matching the Node.js client.
- Client methods are `async fn` and take the request model by value. They return
  `Result<Response, SdkError>`. Requests are created with `Request::new().with_*()`;
  required parameters are checked at call time and return
  `SdkError::MissingParameter`.
- Operation metadata (method, URL template, content type, query/path/header/form/body
  mappings, response headers) is extracted from the TypeScript `ParamCreater` code and
  emitted as Rust code that builds `HttpRequestOptions`.
- Form construction:
  - `FormData.append` / `URLSearchParams.set` of scalar, `String`, `bool`, `f64`,
    `FormValue`, `serde_json::Value` and vectors of those becomes multipart/urlencoded
    parts.
  - Form fields whose model type is a struct/map are serialized as JSON text. (The Node.js
    code passes them to `URLSearchParams.set`, which at runtime stringifies them to
    `[object Object]`; Rust sends a useful JSON representation.)
  - File uploads (`any` fields) use `sdk_core::FormValue`. Create a file with
    `FormValue::from_path("a.png")`, `FormValue::file(bytes, "a.png")`, or
    `FormValue::bytes(bytes)` and optionally set a MIME type with
    `with_content_type`. Multiple parts can be combined with `FormValue::Parts`.
- Dynamic `Content-Type` request headers referenced by some Node.js operations are ignored,
  because the Node.js `HcClient` removes and replaces `Content-Type` from the operation's
  content type as well.
- Path/header parameters whose TypeScript type is a model class (in practice, the empty
  `ResourceType` model used by six `ga` operations) are serialized as JSON strings in Rust.
  The Node.js runtime would substitute `[object Object]` for such a model object; sending
  JSON is deterministic and keeps those operations usable.

## Authentication and HTTP runtime

Port of `HcClient`, `ClientBuilder`, `BaseCredentials`, `BasicCredentials`,
`GlobalCredentials`, `AKSKSigner`, `DerivedAKSKSigner`, `HKDF`, `Region`, `SdkResponse`
and the exception hierarchy.

Implemented:

- `SDK-HMAC-SHA256` signing, canonical URI/query/headers, `X-Sdk-Date` and `Host`.
- `V11-HMAC-SHA256` derived signing and HKDF-SHA256 key derivation.
- `BasicCredentials` (`X-Project-Id`) and `GlobalCredentials` (`X-Domain-Id`).
- Automatic project/domain id discovery through IAM, including the project-creation
  fallback, with the process-wide auth cache.
- OIDC federation: ID-token exchange for unscoped token and temporary AK/SK/security token,
  with expiry-based refresh (40 minute threshold like Node.js).
- Environment-based credential loading from `HUAWEICLOUD_SDK_*` variables.
- `X-Security-Token` and `X-Sdk-Content-Sha256: UNSIGNED-PAYLOAD` for non-JSON requests.
- Response header injection (for example `X-Request-Id`) before deserialization.
- Service errors mapped to client/server/service exception variants using the same
  `error.code`/`error_code` rules as `ExceptionUtil.generalException`.
- One retry against the second endpoint for connection/timeout errors and HTTP 504, with
  request re-signing and endpoint order swap on success.

Intentional differences:

- Logging: the Node.js SDK has a log4js-based logger. The Rust core currently emits no
  logs; errors are returned as `SdkError` values. If needed, logging can be added behind an
  optional `log`/`tracing` integration without changing the public API.
- HTTP options: axios-specific options (`axiosRequestConfig`, `disableSslVerification`) have
  no direct Rust equivalent. `ClientOptions` provides `proxy`, default `headers`,
  `custom_user_agent`, `timeout` and `connect_timeout`. TLS verification is always on
  (Node.js did not actually apply `disableSslVerification` in `DefaultHttpClient`).
- User agent: the default prefix is `huaweicloud-usdk-rust/<version>` instead of
  `huaweicloud-usdk-nodejs/3.0`. The Node.js `~/.huaweicloud/application_id` file is not
  created or read.
- Custom credential types loaded dynamically through `HUAWEICLOUD_SDK_TYPE` are not
  supported. The environment loader understands `BasicCredentials` and
  `GlobalCredentials`; other implementations can implement the `Credential` trait and be
  passed with `ClientBuilder::with_credential`.
- Retry re-signing uses the credential's configured signer (AKSK or derived), whereas the
  Node.js retry path explicitly calls `AKSKSigner.sign`.
- Request bodies must be materialized in memory (`serde_json::Value`, `Vec<u8>`,
  multipart parts); streaming request bodies are not exposed yet. Response bodies are read
  fully into memory, including binary responses.
- Files for multipart uploads are read when constructing `FormValue` (not streamed).
- Response deserialization is typed through serde. JSON values that are not objects/arrays
  or invalid JSON are treated as an empty object, like Node.js; a valid object with an
  unexpected field type returns `SdkError::Serialization` instead of being silently cast.

## Regenerating

```bash
cd huaweicloud-sdk-rust
node tools/generate.mjs             # all services
node tools/generate.mjs vpc ecs     # selected services
node tools/generate.mjs --dry-run   # parse everything, write nothing, report notes
```

The generator reads `../huaweicloud-sdk-nodejs-v3/services/**`, parses TypeScript with the
compiler API and writes `services/<svc>/**` plus the workspace root `Cargo.toml` and
`src/lib.rs`. Statistics, warnings and any generation errors are written to
`tools/generation-report.json`.

Current generation result: 133 services, 159 versions, 47,263 models, 7,809 enums,
160 clients, 13,613 methods, 0 errors, 2 intentional warnings (the two missing Geip request
properties described above).

Tests:

```bash
cargo test -p huaweicloud-sdk-core   # unit + mock-server integration tests
cargo check --workspace              # all generated crates
```
