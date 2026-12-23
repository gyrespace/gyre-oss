//! Signatures on values this service hands out and later takes back.
//!
//! When the service gives a browser something to send back (a link it
//! built, say), a signature lets it tell its own values from ones somebody
//! made up: only the holder of the key can produce a signature that
//! verifies. This is HMAC-SHA-256, from `aws-lc-rs`.

use std::fmt;

use aws_lc_rs::hmac;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

#[cfg(test)]
mod test;

/// Bytes of randomness behind a key from [`MacKey::random`].
pub const KEY_BYTES: usize = 32;

/// A key that signs values and checks the signatures.
///
/// It cannot be read back out, and its `Debug` output shows nothing.
#[derive(Clone)]
pub struct MacKey(hmac::Key);

impl MacKey {
    /// A fresh key from the operating system's random number generator.
    ///
    /// It exists only in this process: what it signed stops verifying when
    /// the process ends. Use it for values that are meant to be short-lived
    /// anyway, and give each purpose its own key.
    pub fn random() -> anyhow::Result<Self> {
        let mut bytes = [0u8; KEY_BYTES];
        getrandom::fill(&mut bytes)
            .map_err(|error| anyhow::anyhow!("failed to read random bytes: {error}"))?;

        Ok(Self::from_bytes(&bytes))
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        Self(hmac::Key::new(hmac::HMAC_SHA256, bytes))
    }

    /// The signature of `message`: 32 bytes, base64url-encoded without
    /// padding, safe to put in a URL.
    ///
    /// Put everything the signature should vouch for into `message`,
    /// including who it was issued to and what for, so it cannot be reused
    /// for someone or something else.
    pub fn sign(&self, message: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(hmac::sign(&self.0, message).as_ref())
    }

    /// Whether `signature` is this key's signature of `message`. The
    /// comparison takes the same time wherever the two differ.
    pub fn verify(&self, message: &[u8], signature: &str) -> bool {
        let Ok(signature) = URL_SAFE_NO_PAD.decode(signature) else {
            return false;
        };

        hmac::verify(&self.0, message, &signature).is_ok()
    }
}

impl fmt::Debug for MacKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MacKey(..)")
    }
}
