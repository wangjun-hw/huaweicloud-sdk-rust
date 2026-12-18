//! Authentication and request signing.

mod credentials;
mod hkdf;
mod iam;
pub(crate) mod signer;

pub use credentials::{BasicCredentials, Credential, GlobalCredentials};
pub use hkdf::derive_key_sha256;
pub use signer::{sign_request, sign_request_derived, AKSKSigner, DerivedAKSKSigner};

/// Default IAM endpoint, matching the Node.js SDK `Constants.DEFAULT_IAM_ENDPOINT`.
pub const DEFAULT_IAM_ENDPOINT: &str = "https://iam.myhuaweicloud.com";

/// Environment variable names understood by the client builder.
pub mod env {
    /// Access key.
    pub const AK: &str = "HUAWEICLOUD_SDK_AK";
    /// Secret key.
    pub const SK: &str = "HUAWEICLOUD_SDK_SK";
    /// Project id.
    pub const PROJECT_ID: &str = "HUAWEICLOUD_SDK_PROJECT_ID";
    /// Domain id.
    pub const DOMAIN_ID: &str = "HUAWEICLOUD_SDK_DOMAIN_ID";
    /// Security token.
    pub const SECURITY_TOKEN: &str = "HUAWEICLOUD_SDK_SECURITY_TOKEN";
    /// IAM endpoint.
    pub const IAM_ENDPOINT: &str = "HUAWEICLOUD_SDK_IAM_ENDPOINT";
    /// Identity provider id (for federated credentials).
    pub const IDP_ID: &str = "HUAWEICLOUD_SDK_IDP_ID";
    /// Path to the ID token file (for federated credentials).
    pub const ID_TOKEN_FILE: &str = "HUAWEICLOUD_SDK_ID_TOKEN_FILE";
    /// Credentials type: `BasicCredentials` (default) or `GlobalCredentials`.
    pub const CREDENTIAL_TYPE: &str = "HUAWEICLOUD_SDK_TYPE";
}
