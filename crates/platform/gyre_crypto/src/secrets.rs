//! Unguessable secrets: making them, and handling them without leaking them.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

#[cfg(test)]
mod test;

/// Bytes of randomness behind each secret from [`random_secret`].
pub const SECRET_BYTES: usize = 32;

/// A fresh, unguessable, URL-safe string: [`SECRET_BYTES`] bytes from the
/// operating system's random number generator, base64url-encoded without
/// padding. Fit for session tokens, OAuth `state`, PKCE verifiers, nonces.
pub fn random_secret() -> anyhow::Result<String> {
    let mut bytes = [0u8; SECRET_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("failed to read random bytes: {error}"))?;

    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// SHA-256 of `data`.
///
/// Storing this in place of a high-entropy secret (a random token) means a
/// leaked database yields nothing that can be presented. It is not a
/// password hash: never use it for a secret a person chose.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// The PKCE S256 challenge for `verifier` (RFC 7636): base64url, without
/// padding, of its SHA-256. A client sends this when it starts a sign-in and
/// the verifier when it finishes one, which proves both came from it.
pub fn pkce_s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()))
}

/// Whether `a` and `b` are equal, taking the same time whether they differ
/// at the first byte or the last. Use it to compare a secret with a value
/// someone presented, so the comparison's timing reveals nothing.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}
