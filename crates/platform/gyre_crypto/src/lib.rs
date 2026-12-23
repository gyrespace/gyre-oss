#![deny(missing_docs)]
//! The workspace's cryptography, in one place.
//!
//! Nothing here invents an algorithm: AES-256-GCM and HMAC-SHA-256 come from
//! `aws-lc-rs`, SHA-256 from `sha2`, constant-time comparison from `subtle`, and
//! randomness from the operating system. What this crate owns is how those
//! are put to use, so that every feature does it the same reviewed way:
//!
//! - [`cipher`] encrypts values before they are stored: the envelope
//!   format, keys, and key rotation.
//! - [`mac`] signs values the service hands out, so it can recognise them
//!   when they come back.
//! - [`secrets`] makes unguessable tokens, and hashes and compares them.
//!
//! Code elsewhere in the workspace should not reach for a crypto primitive
//! directly. If something is missing, add it here.

pub mod cipher;
pub mod mac;
pub mod secrets;
