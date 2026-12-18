//! Minimal IAM client used for automatic project/domain id discovery and for
//! exchanging OIDC ID tokens for temporary AK/SK credentials.

use serde_json::{json, Value};

use crate::client::HcClient;
use crate::http::{HttpRequestOptions, RequestBody};
use crate::SdkError;

pub(crate) const DEFAULT_DURATION_SECONDS: i64 = 6 * 60 * 60;

const NO_DOMAIN_MESSAGE: &str = "No domain id found, please select one of the following solutions:\n\t1. Manually specify domain_id when initializing the credentials.\n\t2. Use the domain account to grant the current account permissions of the IAM service.\n\t3. Use AK/SK of the domain account.";

fn options(method: &str, url: &str, content_type: &str) -> HttpRequestOptions {
    HttpRequestOptions {
        method: method.to_string(),
        url: url.to_string(),
        content_type: Some(content_type.to_string()),
        ..Default::default()
    }
}

fn query_value(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

/// Find the project id for `region`. If the account has no project for the region, the
/// implementation follows the Node.js SDK and tries to create one.
pub(crate) async fn get_project_id(client: &HcClient, region: &str) -> Result<String, SdkError> {
    let mut opts = options("GET", "/v3/projects", "application/json");
    opts.query_params.push(("name".to_string(), region.to_string()));
    let response = client.send_request_value(opts).await?;
    if let Some(projects) = response.value.get("projects").and_then(Value::as_array) {
        if projects.len() == 1 {
            if let Some(id) = projects[0].get("id").and_then(query_value) {
                return Ok(id);
            }
        }
    }
    get_or_create_project_id(client, region).await
}

async fn get_or_create_project_id(client: &HcClient, region: &str) -> Result<String, SdkError> {
    let supported_regions = list_supported_regions(client).await?;
    if supported_regions.is_empty() {
        return Err(SdkError::sdk_exception("failed to list regions"));
    }
    if !supported_regions.iter().any(|r| r == region) {
        return Err(SdkError::sdk_exception(
            "the region input is not supported to create project automatically",
        ));
    }

    let domain_id = get_domain_id(client).await?;
    if domain_id.is_empty() {
        return Err(SdkError::sdk_exception(NO_DOMAIN_MESSAGE));
    }

    let mut opts = options("POST", "/v3/projects", "application/json;charset=UTF-8");
    opts.data = Some(RequestBody::Json(json!({
        "project": { "name": region, "domain_id": domain_id }
    })));
    let response = client.send_request_value(opts).await?;
    response
        .value
        .get("project")
        .and_then(|p| p.get("id"))
        .and_then(query_value)
        .ok_or_else(|| SdkError::sdk_exception("failed to create project"))
}

async fn list_supported_regions(client: &HcClient) -> Result<Vec<String>, SdkError> {
    let response = client
        .send_request_value(options("GET", "/v3/regions", "application/json"))
        .await?;
    let regions = response
        .value
        .get("regions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(regions
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("public"))
        .filter_map(|item| item.get("id").and_then(query_value))
        .collect())
}

/// Return the domain id of the current account.
pub(crate) async fn get_domain_id(client: &HcClient) -> Result<String, SdkError> {
    let response = client
        .send_request_value(options("GET", "/v3/auth/domains", "application/json"))
        .await?;
    let domains = response
        .value
        .get("domains")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if domains.is_empty() {
        return Err(SdkError::sdk_exception(NO_DOMAIN_MESSAGE));
    }
    domains[0]
        .get("id")
        .and_then(query_value)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| SdkError::sdk_exception(NO_DOMAIN_MESSAGE))
}

/// Exchange an OIDC ID token for an unscoped token. `client` must be an IAM client
/// without credentials.
pub(crate) async fn get_unscoped_token_with_id_token(
    client: &HcClient,
    id_token: &str,
    oidc_id: &str,
) -> Result<String, SdkError> {
    let mut opts = options(
        "POST",
        &format!("/v3/OS-FEDERATION/identity_providers/{oidc_id}/protocols/oidc/auth"),
        "application/json",
    );
    opts.headers
        .insert("authorization".to_string(), format!("Bearer {id_token}"));
    opts.headers
        .insert("accep".to_string(), "application/json".to_string());
    opts.data = Some(RequestBody::Json(json!({})));
    opts.response_headers
        .push("X-Subject-Token".to_string());
    let response = client.send_request_value(opts).await?;
    crate::http::header_get(&response.headers, "x-subject-token")
        .map(ToOwned::to_owned)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| {
            SdkError::sdk_exception(
                "Failed to obtain unscoped token, Please check whether the idtoken or idpid parameters are correct.",
            )
        })
}

/// Temporary AK/SK/security token triple returned by IAM.
#[derive(Debug, Clone, Default)]
pub(crate) struct TemporaryCredential {
    pub access: Option<String>,
    pub secret: Option<String>,
    pub securitytoken: Option<String>,
    pub expires_at: Option<String>,
}

/// Exchange an unscoped token for a temporary AK/SK triple.
pub(crate) async fn get_temporary_access_key_by_token(
    client: &HcClient,
    unscoped_token: &str,
) -> Result<TemporaryCredential, SdkError> {
    let mut opts = options("POST", "/v3.0/OS-CREDENTIAL/securitytokens", "application/json");
    opts.headers
        .insert("x-auth-token".to_string(), unscoped_token.to_string());
    opts.data = Some(RequestBody::Json(json!({
        "auth": {
            "identity": {
                "methods": ["token"],
                "token": { "duration_seconds": DEFAULT_DURATION_SECONDS }
            }
        }
    })));
    let response = client.send_request_value(opts).await.map_err(|e| {
        SdkError::sdk_exception(format!("Failed to create temporary access key: {e}"))
    })?;
    let credential = response.value.get("credential").cloned().unwrap_or(Value::Null);
    if credential.is_null() {
        return Err(SdkError::sdk_exception(
            "Failed to obtain temporary access key, Please check whether the idtoken or idpid parameters are correct.",
        ));
    }
    Ok(TemporaryCredential {
        access: credential
            .get("access")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        secret: credential
            .get("secret")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        securitytoken: credential
            .get("securitytoken")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        expires_at: credential
            .get("expires_at")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    })
}
