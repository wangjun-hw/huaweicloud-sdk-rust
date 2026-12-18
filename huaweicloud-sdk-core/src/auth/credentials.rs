//! Credential implementations.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::auth::iam;
use crate::auth::signer::{sign_request, sign_request_derived};
use crate::auth::DEFAULT_IAM_ENDPOINT;
use crate::client::HcClient;
use crate::http::{header_get, HttpRequest};
use crate::util::url_encode;
use crate::SdkError;

const EXPIRATION_THRESHOLD_MILLIS: i64 = 40 * 60 * 1000;

static AUTH_CACHE: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Common interface implemented by credentials.
///
/// This mirrors `ICredential` / `BaseCredentials` in the Node.js SDK. Most users only need
/// [`BasicCredentials`] or [`GlobalCredentials`].
#[async_trait]
pub trait Credential: Send + Sync {
    /// Access key.
    fn ak(&self) -> Option<String>;
    /// Secret key.
    fn sk(&self) -> Option<String>;
    /// Temporary security token.
    fn security_token(&self) -> Option<String>;
    /// Name of the header that carries the project/domain id.
    fn auth_header_name(&self) -> &'static str;
    /// Name of the credentials parameter (`project_id` or `domain_id`).
    fn auth_param_name(&self) -> &'static str;
    /// Current project/domain id, if any.
    fn auth_param(&self) -> Option<String>;
    /// Set the project/domain id.
    fn set_auth_param(&self, value: String);
    /// Custom IAM endpoint.
    fn iam_endpoint(&self) -> Option<String> {
        None
    }
    /// Identity provider id used for OIDC federation.
    fn idp_id(&self) -> Option<String> {
        None
    }
    /// File containing the OIDC ID token.
    fn id_token_file(&self) -> Option<String> {
        None
    }
    /// Expiry time of the temporary token in UNIX milliseconds.
    fn expired_at(&self) -> Option<i64> {
        None
    }
    /// Service name used for derived signing.
    fn derived_auth_service_name(&self) -> Option<String> {
        None
    }
    /// Region id used for derived signing.
    fn region_id(&self) -> Option<String> {
        None
    }
    /// Whether this credential should use derived signing for the request.
    fn is_derived_auth(&self, _request: &HttpRequest) -> bool {
        false
    }
    /// True for `BasicCredentials`; used to mirror the builder's derived-auth behaviour.
    fn is_basic_credentials(&self) -> bool {
        false
    }
    /// Configure derived-auth parameters from the client builder.
    fn set_derived_auth_params(&self, _service_name: &str, _region_id: Option<&str>) {}
    /// Update the mutable credential fields after a federation token exchange.
    fn set_temporary_aksk(
        &self,
        _ak: String,
        _sk: String,
        _security_token: String,
        _expired_at: Option<i64>,
    ) {
    }

    /// Fetch the project/domain id from IAM.
    async fn auth_param_from_iam(&self, client: &HcClient, region: &str) -> Result<String, SdkError>;

    /// Sign an already prepared request in place and update its headers.
    fn sign_request(&self, request: &mut HttpRequest) -> Result<(), SdkError> {
        let ak = self
            .ak()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| SdkError::sdk_exception("AK cannot be empty or undefined."))?;
        let sk = self
            .sk()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| SdkError::sdk_exception("SK cannot be empty or undefined."))?;

        let headers = if self.is_derived_auth(request) {
            let region = self
                .region_id()
                .ok_or_else(|| SdkError::sdk_exception("derived auth requires region id"))?;
            let service = self
                .derived_auth_service_name()
                .ok_or_else(|| SdkError::sdk_exception("derived auth requires service name"))?;
            sign_request_derived(request, &ak, &sk, &region, &service)?
        } else {
            sign_request(request, &ak, &sk)?
        };
        request.headers = headers;
        Ok(())
    }

    /// Resolve the project/domain id, using the global cache when possible.
    async fn process_auth_params(&self, client: &HcClient, region: &str) -> Result<(), SdkError> {
        if self.auth_param().filter(|v| !v.is_empty()).is_some() {
            return Ok(());
        }

        let identity = match self.ak() {
            Some(ak) if !ak.trim().is_empty() => Some(ak),
            _ => match self.idp_id() {
                Some(idp) if !idp.trim().is_empty() => Some(idp),
                _ => None,
            },
        };
        let cache_name = match identity {
            Some(identity) => format!("{identity}{region}{}", self.auth_param_name()),
            None => String::new(),
        };

        if !cache_name.is_empty() {
            if let Ok(cache) = AUTH_CACHE.lock() {
                if let Some(cached) = cache.get(&cache_name) {
                    self.set_auth_param(cached.clone());
                    return Ok(());
                }
            }
        }

        let param = self.auth_param_from_iam(client, region).await?;
        if !cache_name.is_empty() {
            if let Ok(mut cache) = AUTH_CACHE.lock() {
                cache.insert(cache_name, param.clone());
            }
        }
        self.set_auth_param(param);
        Ok(())
    }

    /// Apply path parameters, auth headers and signing to a request.
    async fn process_auth_request(
        &self,
        client: &HcClient,
        mut request: HttpRequest,
    ) -> Result<HttpRequest, SdkError> {
        if self.need_update_federal_auth_token() {
            self.update_federal_auth_token(client).await?;
        }

        if self.ak().unwrap_or_default().is_empty() {
            return Err(SdkError::sdk_exception("AK cannot be empty or undefined."));
        }
        if self.sk().unwrap_or_default().is_empty() {
            return Err(SdkError::sdk_exception("SK cannot be empty or undefined."));
        }

        let auth_param = self.auth_param();
        if let Some(value) = auth_param.as_ref().filter(|v| !v.is_empty()) {
            let encoded = url_encode(value);
            let placeholder = format!("{{{}}}", self.auth_param_name());
            request.path = request.path.replacen(&placeholder, &encoded, 1);
        }

        let mut headers = request.headers;

        if let Some(token) = self.security_token().filter(|v| !v.is_empty()) {
            if header_get(&headers, "x-security-token").is_none() {
                headers.insert("x-security-token".to_string(), token);
            }
        }
        if let Some(param) = auth_param.as_ref().filter(|v| !v.is_empty()) {
            let header_name = self.auth_header_name().to_ascii_lowercase();
            if header_get(&headers, &header_name).is_none() {
                headers.insert(header_name, param.clone());
            }
        }

        let is_json = match header_get(&headers, "content-type") {
            Some(content_type) => content_type.eq_ignore_ascii_case("application/json"),
            None => true,
        };
        if !is_json && header_get(&headers, "x-sdk-content-sha256").is_none() {
            headers.insert(
                "x-sdk-content-sha256".to_string(),
                "UNSIGNED-PAYLOAD".to_string(),
            );
        }

        request.headers = headers;
        self.sign_request(&mut request)?;
        Ok(request)
    }

    /// Whether the federation token needs to be refreshed before the next request.
    fn need_update_federal_auth_token(&self) -> bool {
        if self.idp_id().is_none() || self.id_token_file().is_none() {
            return false;
        }
        match (self.security_token(), self.expired_at()) {
            (Some(token), Some(expired_at)) if !token.is_empty() => {
                let now = Utc::now().timestamp_millis();
                expired_at - now < EXPIRATION_THRESHOLD_MILLIS
            }
            _ => true,
        }
    }

    /// Exchange the ID token for temporary AK/SK credentials.
    async fn update_federal_auth_token(&self, client: &HcClient) -> Result<(), SdkError> {
        let (Some(id_token_file), Some(idp_id)) = (self.id_token_file(), self.idp_id()) else {
            return Err(SdkError::sdk_exception("idTokenFile or idpId is null."));
        };

        let id_token = std::fs::read_to_string(&id_token_file)
            .map_err(|e| {
                SdkError::sdk_exception(format!(
                    "Failed to update federal auth token by ID token: {e}"
                ))
            })?
            .trim()
            .to_string();
        if id_token.is_empty() {
            return Err(SdkError::sdk_exception(format!(
                "idTokenFile content is null, idTokenFile: {id_token_file}"
            )));
        }

        let endpoint = self
            .iam_endpoint()
            .unwrap_or_else(|| DEFAULT_IAM_ENDPOINT.to_string());
        let iam_client = client.override_endpoints_without_credential(vec![endpoint]);

        let result: Result<(), SdkError> = async {
            let unscoped =
                iam::get_unscoped_token_with_id_token(&iam_client, &id_token, &idp_id).await?;
            let credential =
                iam::get_temporary_access_key_by_token(&iam_client, &unscoped).await?;
            let expired_at = credential.expires_at.as_deref().and_then(parse_expires_at);
            self.set_temporary_aksk(
                credential.access.unwrap_or_default(),
                credential.secret.unwrap_or_default(),
                credential.securitytoken.unwrap_or_default(),
                expired_at,
            );
            Ok(())
        }
        .await;

        result.map_err(|e| {
            SdkError::sdk_exception(format!(
                "Failed to update federal auth token by ID token: {e}"
            ))
        })
    }
}

fn parse_expires_at(value: &str) -> Option<i64> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(value) {
        return Some(dt.with_timezone(&Utc).timestamp_millis());
    }
    let trimmed = value.replace("000Z", "Z");
    DateTime::parse_from_rfc3339(&trimmed)
        .ok()
        .map(|dt| dt.with_timezone(&Utc).timestamp_millis())
}

type DerivedPredicate = Arc<dyn Fn(&HttpRequest) -> bool + Send + Sync>;

struct CredentialState {
    ak: Option<String>,
    sk: Option<String>,
    security_token: Option<String>,
    auth_param: Option<String>,
    expired_at: Option<i64>,
    region_id: Option<String>,
    derived_auth_service_name: Option<String>,
    iam_endpoint: Option<String>,
    idp_id: Option<String>,
    id_token_file: Option<String>,
    derived_predicate: Option<DerivedPredicate>,
}

impl Default for CredentialState {
    fn default() -> Self {
        Self {
            ak: None,
            sk: None,
            security_token: None,
            auth_param: None,
            expired_at: None,
            region_id: None,
            derived_auth_service_name: None,
            iam_endpoint: None,
            idp_id: None,
            id_token_file: None,
            derived_predicate: None,
        }
    }
}

struct CredentialCore {
    state: RwLock<CredentialState>,
    auth_header_name: &'static str,
    auth_param_name: &'static str,
}

impl CredentialCore {
    fn new(auth_header_name: &'static str, auth_param_name: &'static str) -> Self {
        Self {
            state: RwLock::new(CredentialState::default()),
            auth_header_name,
            auth_param_name,
        }
    }
}

macro_rules! credential_common_methods {
    ($ty:ident) => {
        impl $ty {
            /// Set the access key.
            pub fn with_ak(self, ak: impl Into<String>) -> Self {
                self.core.state.write().unwrap().ak = Some(ak.into());
                self
            }
            /// Set the secret key.
            pub fn with_sk(self, sk: impl Into<String>) -> Self {
                self.core.state.write().unwrap().sk = Some(sk.into());
                self
            }
            /// Set a temporary security token.
            pub fn with_security_token(self, token: impl Into<String>) -> Self {
                self.core.state.write().unwrap().security_token = Some(token.into());
                self
            }
            /// Override the IAM endpoint.
            pub fn with_iam_endpoint(self, endpoint: impl Into<String>) -> Self {
                self.core.state.write().unwrap().iam_endpoint = Some(endpoint.into());
                self
            }
            /// Configure OIDC federation.
            pub fn with_idp_id(self, idp_id: impl Into<String>) -> Self {
                self.core.state.write().unwrap().idp_id = Some(idp_id.into());
                self
            }
            /// Configure the ID token file used by OIDC federation.
            pub fn with_id_token_file(self, path: impl Into<String>) -> Self {
                self.core.state.write().unwrap().id_token_file = Some(path.into());
                self
            }
            /// Set the region id used for derived signing.
            pub fn with_region_id(self, region_id: impl Into<String>) -> Self {
                self.core.state.write().unwrap().region_id = Some(region_id.into());
                self
            }
            /// Set the service name used for derived signing.
            pub fn with_derived_auth_service_name(self, service_name: impl Into<String>) -> Self {
                self.core.state.write().unwrap().derived_auth_service_name =
                    Some(service_name.into());
                self
            }
            /// Set the predicate that decides whether a request uses derived signing.
            pub fn with_derived_predicate<F>(self, predicate: F) -> Self
            where
                F: Fn(&HttpRequest) -> bool + Send + Sync + 'static,
            {
                self.core.state.write().unwrap().derived_predicate = Some(Arc::new(predicate));
                self
            }
            /// Set the access key.
            pub fn set_ak(&self, ak: impl Into<String>) {
                self.core.state.write().unwrap().ak = Some(ak.into());
            }
            /// Set the secret key.
            pub fn set_sk(&self, sk: impl Into<String>) {
                self.core.state.write().unwrap().sk = Some(sk.into());
            }
            /// Set a temporary security token.
            pub fn set_security_token(&self, token: impl Into<String>) {
                self.core.state.write().unwrap().security_token = Some(token.into());
            }
            /// Get the access key.
            pub fn ak(&self) -> Option<String> {
                self.core.state.read().unwrap().ak.clone()
            }
            /// Get the secret key.
            pub fn sk(&self) -> Option<String> {
                self.core.state.read().unwrap().sk.clone()
            }
            /// Get the temporary security token.
            pub fn security_token(&self) -> Option<String> {
                self.core.state.read().unwrap().security_token.clone()
            }
            /// Get the region id used by derived signing.
            pub fn region_id(&self) -> Option<String> {
                self.core.state.read().unwrap().region_id.clone()
            }
            /// Get the service name used by derived signing.
            pub fn derived_auth_service_name(&self) -> Option<String> {
                self.core.state.read().unwrap().derived_auth_service_name.clone()
            }
        }

    };
}

/// Credentials scoped to a project (`X-Project-Id`).
#[derive(Clone)]
pub struct BasicCredentials {
    core: Arc<CredentialCore>,
}

impl Default for BasicCredentials {
    fn default() -> Self {
        Self {
            core: Arc::new(CredentialCore::new("X-Project-Id", "project_id")),
        }
    }
}

impl BasicCredentials {
    /// Create basic credentials with an AK and SK.
    pub fn new(ak: impl Into<String>, sk: impl Into<String>) -> Self {
        Self::default().with_ak(ak).with_sk(sk)
    }
    /// Set the project id.
    pub fn with_project_id(self, project_id: impl Into<String>) -> Self {
        self.core.state.write().unwrap().auth_param = Some(project_id.into());
        self
    }
    /// Set the project id.
    pub fn set_project_id(&self, project_id: impl Into<String>) {
        self.core.state.write().unwrap().auth_param = Some(project_id.into());
    }
    /// Get the project id, if configured.
    pub fn project_id(&self) -> Option<String> {
        self.core.state.read().unwrap().auth_param.clone()
    }
}

credential_common_methods!(BasicCredentials);

#[async_trait]
impl Credential for BasicCredentials {
    fn ak(&self) -> Option<String> {
        self.core.state.read().unwrap().ak.clone()
    }
    fn sk(&self) -> Option<String> {
        self.core.state.read().unwrap().sk.clone()
    }
    fn security_token(&self) -> Option<String> {
        self.core.state.read().unwrap().security_token.clone()
    }
    fn auth_header_name(&self) -> &'static str {
        self.core.auth_header_name
    }
    fn auth_param_name(&self) -> &'static str {
        self.core.auth_param_name
    }
    fn auth_param(&self) -> Option<String> {
        self.core.state.read().unwrap().auth_param.clone()
    }
    fn set_auth_param(&self, value: String) {
        self.core.state.write().unwrap().auth_param = Some(value);
    }
    fn iam_endpoint(&self) -> Option<String> {
        self.core.state.read().unwrap().iam_endpoint.clone()
    }
    fn idp_id(&self) -> Option<String> {
        self.core.state.read().unwrap().idp_id.clone()
    }
    fn id_token_file(&self) -> Option<String> {
        self.core.state.read().unwrap().id_token_file.clone()
    }
    fn expired_at(&self) -> Option<i64> {
        self.core.state.read().unwrap().expired_at
    }
    fn derived_auth_service_name(&self) -> Option<String> {
        self.core.state.read().unwrap().derived_auth_service_name.clone()
    }
    fn region_id(&self) -> Option<String> {
        self.core.state.read().unwrap().region_id.clone()
    }
    fn is_derived_auth(&self, request: &HttpRequest) -> bool {
        let guard = self.core.state.read().unwrap();
        match &guard.derived_predicate {
            Some(predicate) => predicate(request),
            None => false,
        }
    }
    fn is_basic_credentials(&self) -> bool {
        true
    }
    fn set_derived_auth_params(&self, service_name: &str, region_id: Option<&str>) {
        let mut state = self.core.state.write().unwrap();
        if !service_name.is_empty() {
            state.derived_auth_service_name = Some(service_name.to_string());
        }
        if let Some(region_id) = region_id.filter(|r| !r.is_empty()) {
            state.region_id = Some(region_id.to_string());
        }
    }
    fn set_temporary_aksk(
        &self,
        ak: String,
        sk: String,
        security_token: String,
        expired_at: Option<i64>,
    ) {
        let mut state = self.core.state.write().unwrap();
        state.ak = Some(ak);
        state.sk = Some(sk);
        state.security_token = Some(security_token);
        state.expired_at = expired_at;
    }
    async fn auth_param_from_iam(&self, client: &HcClient, region: &str) -> Result<String, SdkError> {
        let endpoint = self
            .iam_endpoint()
            .unwrap_or_else(|| DEFAULT_IAM_ENDPOINT.to_string());
        let iam_client = client.override_endpoints(vec![endpoint]);
        iam::get_project_id(&iam_client, region).await
    }
}

/// Credentials scoped to an account/domain (`X-Domain-Id`).
#[derive(Clone)]
pub struct GlobalCredentials {
    core: Arc<CredentialCore>,
}

impl Default for GlobalCredentials {
    fn default() -> Self {
        Self {
            core: Arc::new(CredentialCore::new("X-Domain-Id", "domain_id")),
        }
    }
}

impl GlobalCredentials {
    /// Create global credentials with an AK, SK and domain id.
    pub fn new(
        ak: impl Into<String>,
        sk: impl Into<String>,
        domain_id: impl Into<String>,
    ) -> Self {
        Self::default()
            .with_ak(ak)
            .with_sk(sk)
            .with_domain_id(domain_id)
    }
    /// Set the domain id.
    pub fn with_domain_id(self, domain_id: impl Into<String>) -> Self {
        self.core.state.write().unwrap().auth_param = Some(domain_id.into());
        self
    }
    /// Set the domain id.
    pub fn set_domain_id(&self, domain_id: impl Into<String>) {
        self.core.state.write().unwrap().auth_param = Some(domain_id.into());
    }
    /// Get the domain id, if configured.
    pub fn domain_id(&self) -> Option<String> {
        self.core.state.read().unwrap().auth_param.clone()
    }
}

credential_common_methods!(GlobalCredentials);

#[async_trait]
impl Credential for GlobalCredentials {
    fn ak(&self) -> Option<String> {
        self.core.state.read().unwrap().ak.clone()
    }
    fn sk(&self) -> Option<String> {
        self.core.state.read().unwrap().sk.clone()
    }
    fn security_token(&self) -> Option<String> {
        self.core.state.read().unwrap().security_token.clone()
    }
    fn auth_header_name(&self) -> &'static str {
        self.core.auth_header_name
    }
    fn auth_param_name(&self) -> &'static str {
        self.core.auth_param_name
    }
    fn auth_param(&self) -> Option<String> {
        self.core.state.read().unwrap().auth_param.clone()
    }
    fn set_auth_param(&self, value: String) {
        self.core.state.write().unwrap().auth_param = Some(value);
    }
    fn iam_endpoint(&self) -> Option<String> {
        self.core.state.read().unwrap().iam_endpoint.clone()
    }
    fn idp_id(&self) -> Option<String> {
        self.core.state.read().unwrap().idp_id.clone()
    }
    fn id_token_file(&self) -> Option<String> {
        self.core.state.read().unwrap().id_token_file.clone()
    }
    fn expired_at(&self) -> Option<i64> {
        self.core.state.read().unwrap().expired_at
    }
    fn derived_auth_service_name(&self) -> Option<String> {
        self.core.state.read().unwrap().derived_auth_service_name.clone()
    }
    fn region_id(&self) -> Option<String> {
        self.core.state.read().unwrap().region_id.clone()
    }
    fn is_derived_auth(&self, request: &HttpRequest) -> bool {
        let guard = self.core.state.read().unwrap();
        match &guard.derived_predicate {
            Some(predicate) => predicate(request),
            None => false,
        }
    }
    fn set_derived_auth_params(&self, service_name: &str, region_id: Option<&str>) {
        let mut state = self.core.state.write().unwrap();
        if !service_name.is_empty() {
            state.derived_auth_service_name = Some(service_name.to_string());
        }
        if let Some(region_id) = region_id.filter(|r| !r.is_empty()) {
            state.region_id = Some(region_id.to_string());
        }
    }
    fn set_temporary_aksk(
        &self,
        ak: String,
        sk: String,
        security_token: String,
        expired_at: Option<i64>,
    ) {
        let mut state = self.core.state.write().unwrap();
        state.ak = Some(ak);
        state.sk = Some(sk);
        state.security_token = Some(security_token);
        state.expired_at = expired_at;
    }
    async fn auth_param_from_iam(&self, client: &HcClient, _region: &str) -> Result<String, SdkError> {
        let endpoint = self
            .iam_endpoint()
            .unwrap_or_else(|| DEFAULT_IAM_ENDPOINT.to_string());
        let iam_client = client.override_endpoints(vec![endpoint]);
        iam::get_domain_id(&iam_client).await
    }
}
