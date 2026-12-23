//! Encryption of values before they are stored.
//!
//! A value is encrypted with AES-256-GCM and stored as ciphertext, so
//! reading the database (a backup, a replica, a SQL console) reveals nothing
//! of it without the key.
//!
//! Each stored value is an envelope:
//!
//! ```text
//! version (1 byte) | key id (4 bytes) | nonce (12 bytes) | ciphertext + tag
//! ```
//!
//! - The **nonce** is random and fresh for every value.
//! - The **key id** says which key sealed the value, so a previous key can
//!   still open old values while a new one seals new ones.
//! - The value is **bound** to where it is stored. The caller passes bytes
//!   that name the place (table, owner, row, column); they are authenticated
//!   with the value, never stored. A ciphertext copied to another row,
//!   another person or another column fails to open instead of showing up
//!   as someone else's data.
//!
//! Use one [`Cipher`], with its own key, per kind of data, so a leaked key
//! exposes only that kind.

use anyhow::Context;
use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod test;

/// Bytes in an AES-256 key.
pub const KEY_BYTES: usize = 32;

/// Bytes in the shortest possible envelope: the header and the tag around an
/// empty value. A database can use it to refuse anything that is not one.
pub const MIN_ENVELOPE_BYTES: usize = HEADER_BYTES + TAG_BYTES;

/// The envelope layout this code writes.
const VERSION: u8 = 1;

const KEY_ID_BYTES: usize = 4;

/// Bytes before the ciphertext: version, key id, nonce.
const HEADER_BYTES: usize = 1 + KEY_ID_BYTES + NONCE_LEN;

/// Bytes of authentication tag after the ciphertext.
const TAG_BYTES: usize = 16;

/// Mixed into the hash that names a key. The wording dates from when email
/// was the only thing encrypted; it must never change, because it decides
/// every key's id, and stored envelopes find their key by that id.
const KEY_ID_LABEL: &[u8] = b"gyre email encryption key id";

/// One AES-256-GCM key and the id it is known by.
struct Key {
    id: [u8; KEY_ID_BYTES],
    aead: RandomizedNonceKey,
}

impl Key {
    fn new(bytes: &[u8]) -> anyhow::Result<Self> {
        anyhow::ensure!(
            bytes.len() == KEY_BYTES,
            "an encryption key must be {KEY_BYTES} bytes"
        );

        // The id is public (it sits in front of every ciphertext). A hash of
        // the key identifies it without revealing anything usable.
        let digest = Sha256::new()
            .chain_update(KEY_ID_LABEL)
            .chain_update(bytes)
            .finalize();
        let mut id = [0u8; KEY_ID_BYTES];
        id.copy_from_slice(&digest[..KEY_ID_BYTES]);

        let aead = RandomizedNonceKey::new(&AES_256_GCM, bytes)
            .map_err(|_| anyhow::anyhow!("could not set up the encryption key"))?;

        Ok(Self { id, aead })
    }

    fn from_base64(encoded: &str) -> anyhow::Result<Self> {
        let bytes = STANDARD
            .decode(encoded.trim())
            .map_err(|_| anyhow::anyhow!("an encryption key must be base64"))?;

        Self::new(&bytes)
    }
}

/// Seals values for storage and opens them again.
pub struct Cipher {
    /// Seals every new value, and opens values it sealed.
    current: Key,
    /// Only opens: the key in use before the last rotation, if any.
    previous: Option<Key>,
}

impl Cipher {
    /// Build a cipher from base64-encoded 32-byte keys, as configuration
    /// supplies them. `previous` is the key that was current before a
    /// rotation; values it sealed stay readable until they are rewritten.
    ///
    /// Errors never include key material.
    pub fn from_base64(current: &str, previous: Option<&str>) -> anyhow::Result<Self> {
        Ok(Self {
            current: Key::from_base64(current).context("the current key is not usable")?,
            previous: previous
                .map(Key::from_base64)
                .transpose()
                .context("the previous key is not usable")?,
        })
    }

    /// Encrypt `plaintext` for storage at the place `bound_to` names.
    ///
    /// `bound_to` must identify the place unambiguously: build it so that
    /// two different places can never produce the same bytes (fixed-length
    /// or delimiter-free fields first, the free-form one last).
    pub fn seal(&self, plaintext: &str, bound_to: &[u8]) -> anyhow::Result<Vec<u8>> {
        let mut sealed = plaintext.as_bytes().to_vec();

        let nonce = self
            .current
            .aead
            .seal_in_place_append_tag(Aad::from(bound_to), &mut sealed)
            .map_err(|_| anyhow::anyhow!("could not encrypt the value"))?;

        let mut envelope = Vec::with_capacity(HEADER_BYTES + sealed.len());
        envelope.push(VERSION);
        envelope.extend_from_slice(&self.current.id);
        envelope.extend_from_slice(nonce.as_ref());
        envelope.extend_from_slice(&sealed);

        Ok(envelope)
    }

    /// Decrypt a value read from the place `bound_to` names: the same bytes
    /// it was sealed with.
    ///
    /// Fails when the envelope was sealed by a key this cipher does not
    /// hold, was altered, or was stored at a different place.
    pub fn open(&self, envelope: &[u8], bound_to: &[u8]) -> anyhow::Result<String> {
        let (header, sealed) = envelope
            .split_at_checked(HEADER_BYTES)
            .context("the stored value is too short to be an envelope")?;

        anyhow::ensure!(
            header[0] == VERSION,
            "the stored value has an unknown envelope version"
        );

        let key_id = &header[1..1 + KEY_ID_BYTES];
        let key = [Some(&self.current), self.previous.as_ref()]
            .into_iter()
            .flatten()
            .find(|key| key.id == key_id)
            .context("the stored value was encrypted with a key that is not configured")?;

        let nonce = Nonce::try_assume_unique_for_key(&header[1 + KEY_ID_BYTES..])
            .map_err(|_| anyhow::anyhow!("the stored value has a malformed nonce"))?;

        let mut sealed = sealed.to_vec();
        let plaintext = key
            .aead
            .open_in_place(nonce, Aad::from(bound_to), &mut sealed)
            .map_err(|_| {
                anyhow::anyhow!("the stored value failed authentication: it was altered or moved")
            })?;

        String::from_utf8(plaintext.to_vec()).context("the decrypted value is not text")
    }
}
