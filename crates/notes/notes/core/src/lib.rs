#![deny(missing_docs)]
//! Notes: the domain models, the ports and the service that owns note policy.
//!
//! HTTP lives in `notes_inbound` and SQL in `notes_outbound`. This crate does
//! no I/O and must not depend on either adapter.

pub mod models;
pub mod ports;
pub mod service;
