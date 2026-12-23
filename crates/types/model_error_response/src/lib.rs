#![deny(missing_docs)]
//! The JSON body every HTTP error response carries.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Error body returned by every failing endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ErrorResponse {
    /// Human-readable description, safe to show to the caller.
    pub message: String,
}

impl ErrorResponse {
    /// Build an error body from a message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}
