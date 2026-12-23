#![deny(missing_docs)]
//! Part of `notes`: the inbound adapters that drive the core. Today that is
//! the HTTP API.

pub mod axum_router;

use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use model_error_response::ErrorResponse;
use notes_core::models::NoteError;

/// Every way a notes request fails, rendered as the shared JSON error body.
///
/// The domain error knows nothing about HTTP; this adapter picks the status
/// code and hides internal failures from the caller.
#[derive(Debug)]
pub enum NoteApiError {
    /// The notes service refused or failed the request.
    Note(NoteError),
    /// The request could not be parsed. Carries axum's own status and text so
    /// callers get them as JSON instead of axum's plain-text default.
    Malformed {
        /// The status axum chose for the rejection.
        status: StatusCode,
        /// What was wrong with the request.
        message: String,
    },
}

impl From<NoteError> for NoteApiError {
    fn from(error: NoteError) -> Self {
        Self::Note(error)
    }
}

impl From<JsonRejection> for NoteApiError {
    fn from(rejection: JsonRejection) -> Self {
        Self::Malformed {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<PathRejection> for NoteApiError {
    fn from(rejection: PathRejection) -> Self {
        Self::Malformed {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl IntoResponse for NoteApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Malformed { status, message } => (status, message),
            Self::Note(error) => {
                let status = match &error {
                    NoteError::EmptyTitle | NoteError::TitleTooLong | NoteError::BodyTooLong => {
                        StatusCode::UNPROCESSABLE_ENTITY
                    }
                    NoteError::NotFound => StatusCode::NOT_FOUND,
                    NoteError::Internal(cause) => {
                        tracing::error!(error = ?cause, "notes request failed");
                        StatusCode::INTERNAL_SERVER_ERROR
                    }
                };

                // `NoteError`'s display text is written for callers; the
                // internal variant's is a fixed string that hides the cause.
                (status, error.to_string())
            }
        };

        (status, Json(ErrorResponse::new(message))).into_response()
    }
}
