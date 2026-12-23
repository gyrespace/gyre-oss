#![deny(missing_docs)]
//! Part of `emails`: the inbound adapters that drive the core. Today that is
//! the HTTP API the web app's inbox, message and compose pages use, and the
//! background task that keeps each connected mailbox importing.

pub mod axum_router;
pub mod html_document;
pub mod image_response;
pub mod sync;

use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection, QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use emails_core::models::EmailError;
use model_error_response::ErrorResponse;

/// Every way an emails request fails, rendered as the shared JSON error body.
///
/// The domain error knows nothing about HTTP; this adapter picks the status
/// code and hides internal failures from the caller.
#[derive(Debug)]
pub enum EmailApiError {
    /// The emails service refused or failed the request.
    Email(EmailError),
    /// The request could not be parsed. Carries axum's own status and text so
    /// callers get them as JSON instead of axum's plain-text default.
    Malformed {
        /// The status axum chose for the rejection.
        status: StatusCode,
        /// What was wrong with the request.
        message: String,
    },
}

impl From<EmailError> for EmailApiError {
    fn from(error: EmailError) -> Self {
        Self::Email(error)
    }
}

impl From<JsonRejection> for EmailApiError {
    fn from(rejection: JsonRejection) -> Self {
        Self::Malformed {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<QueryRejection> for EmailApiError {
    fn from(rejection: QueryRejection) -> Self {
        Self::Malformed {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<PathRejection> for EmailApiError {
    fn from(rejection: PathRejection) -> Self {
        Self::Malformed {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl IntoResponse for EmailApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Malformed { status, message } => (status, message),
            Self::Email(error) => {
                let status = match &error {
                    EmailError::NotFound => StatusCode::NOT_FOUND,
                    // The web app keys on 409 to offer "reconnect Gmail".
                    EmailError::MailboxNotConnected => StatusCode::CONFLICT,
                    EmailError::TooManyMarked
                    | EmailError::NoRecipients
                    | EmailError::TooManyRecipients
                    | EmailError::InvalidRecipient(_)
                    | EmailError::SubjectNotOneLine
                    | EmailError::SubjectTooLong
                    | EmailError::BodyTooLong
                    | EmailError::ForwardTooLarge
                    | EmailError::EmptyMessage
                    | EmailError::SendRejected(_) => StatusCode::UNPROCESSABLE_ENTITY,
                    EmailError::MailUnavailable | EmailError::ImageUnavailable => {
                        StatusCode::BAD_GATEWAY
                    }
                    EmailError::RateLimited => StatusCode::SERVICE_UNAVAILABLE,
                    EmailError::Internal(cause) => {
                        tracing::error!(error = ?cause, "emails request failed");
                        StatusCode::INTERNAL_SERVER_ERROR
                    }
                };

                // `EmailError`'s display text is written for callers; the
                // internal variant's is a fixed string that hides the cause.
                (status, error.to_string())
            }
        };

        (status, Json(ErrorResponse::new(message))).into_response()
    }
}
