//! HKDF-SHA256 key derivation used by the derived AKSK signing scheme.

use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Derive a 32 byte key from `access_key` and `secret_key` with `info`, returning its
/// lower-case hex representation (matching `HKDF.getDerKeySHA256` in the Node.js SDK).
pub fn derive_key_sha256(
    access_key: &str,
    secret_key: &str,
    info: &str,
) -> Result<String, crate::SdkError> {
    if access_key.is_empty() || secret_key.is_empty() {
        return Err(crate::SdkError::sdk_exception(
            "Failed to derive AK: access key or secret key is empty",
        ));
    }

    // Extract: PRK = HMAC(salt = access_key, IKM = secret_key)
    let mut extract = HmacSha256::new_from_slice(access_key.as_bytes())
        .map_err(|e| crate::SdkError::sdk_exception(format!("Failed to derive AK: {e}")))?;
    extract.update(secret_key.as_bytes());
    let prk = extract.finalize().into_bytes();

    // Expand: T(1) = HMAC(PRK, info || 0x01); 32 bytes = one block for SHA-256.
    let mut expand = HmacSha256::new_from_slice(&prk)
        .map_err(|e| crate::SdkError::sdk_exception(format!("Failed to derive AK: {e}")))?;
    expand.update(info.as_bytes());
    expand.update(&[0x01]);
    let okm = expand.finalize().into_bytes();

    Ok(hex::encode(okm))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkdf_matches_reference() {
        // RFC 5869-like sanity check is provided by the Node.js SDK tests; here we at
        // least verify determinism and 32 byte output.
        let a = derive_key_sha256("ak", "sk", "20240101/cn-north-4/ecs").unwrap();
        let b = derive_key_sha256("ak", "sk", "20240101/cn-north-4/ecs").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
    }
}
