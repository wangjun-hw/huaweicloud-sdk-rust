//! Huawei Cloud SDK for Rust – core runtime.
//!
//! This crate is the Rust counterpart of `@huaweicloud/huaweicloud-sdk-core`. It provides
//! credentials, AKSK request signing, the generic client runtime and response/error types
//! used by all generated service crates in this repository.
//!
//! # Example
//!
//! ```no_run
//! use huaweicloud_sdk_core::{BasicCredentials, ClientBuilder, HcClient, HttpRequestOptions};
//!
//! # async fn example() -> Result<(), huaweicloud_sdk_core::SdkError> {
//! let client = ClientBuilder::new(|hc| hc)
//!     .with_credential(BasicCredentials::new("ak", "sk").with_project_id("project-id"))
//!     .with_endpoint("https://vpc.cn-north-4.myhuaweicloud.com")
//!     .build()?;
//!
//! let options = HttpRequestOptions {
//!     method: "GET".into(),
//!     url: "/v3/{project_id}/vpcs".into(),
//!     content_type: Some("application/json".into()),
//!     ..Default::default()
//! };
//! let _ = client.send_request_value(options).await?;
//! # Ok(())
//! # }
//! ```

#![warn(missing_docs)]

pub mod auth;
pub mod client;
pub mod error;
pub mod http;
pub mod region;
pub mod response;
pub mod util;

pub use auth::{
    AKSKSigner, BasicCredentials, Credential, DerivedAKSKSigner, GlobalCredentials,
};
pub use client::{ClientBuilder, ClientOptions, HcClient, ValueResponse};
pub use error::{SdkError, ServiceResponseException};
pub use http::{
    FormValue, Headers, HttpRequest, HttpRequestOptions, HttpResponse, IntoFormParts, RequestBody,
};
pub use region::Region;
pub use response::SdkResponse;

/// SDK version, kept in sync with the Node.js SDK package version.
pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");
