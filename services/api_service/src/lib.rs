//! The API service: the composition root that wires the domain crates'
//! adapters together and serves them over HTTP.
//!
//! No business logic lives here. Policy belongs in a `*_core` crate, HTTP
//! handlers in `*_inbound`, and SQL in `*_outbound`.

pub mod api;
pub mod config;
pub mod health;
pub mod mailbox_session;
pub mod version;
