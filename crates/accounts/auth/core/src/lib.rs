#![deny(missing_docs)]
//! Sign-in with Google and the sessions it creates: the models, the ports and
//! the service that owns the policy.
//!
//! HTTP and cookies live in `auth_inbound`; Google's endpoints and SQL live in
//! `auth_outbound`. This crate does no I/O and must not depend on either.

pub mod models;
pub mod ports;
pub mod service;
