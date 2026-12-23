#![deny(missing_docs)]
//! Part of `auth`: the inbound adapters that drive the core. The HTTP routes
//! for signing in and out, and the middleware that protects other routes.

pub mod axum_router;
pub mod cookies;

use auth_core::models::AuthError;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use model_error_response::ErrorResponse;

/// HTTP rendering of an [`AuthError`] for JSON endpoints.
///
/// The browser-navigation endpoints (login and callback) redirect instead;
/// see [`axum_router`].
#[derive(Debug)]
pub struct AuthApiError(AuthError);

impl From<AuthError> for AuthApiError {
    fn from(error: AuthError) -> Self {
        Self(error)
    }
}

/// A request body that could not be read, rendered as the shared JSON error
/// body instead of axum's plain text.
#[derive(Debug)]
pub struct MalformedRequest(axum::extract::rejection::JsonRejection);

impl From<axum::extract::rejection::JsonRejection> for MalformedRequest {
    fn from(rejection: axum::extract::rejection::JsonRejection) -> Self {
        Self(rejection)
    }
}

impl IntoResponse for MalformedRequest {
    fn into_response(self) -> Response {
        (
            self.0.status(),
            Json(ErrorResponse::new(self.0.body_text())),
        )
            .into_response()
    }
}

impl IntoResponse for AuthApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            AuthError::Unauthenticated => StatusCode::UNAUTHORIZED,
            AuthError::LoginRejected | AuthError::UnverifiedEmail => StatusCode::FORBIDDEN,
            AuthError::InvalidDisplayName(_) | AuthError::InvalidAvatar(_) => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            AuthError::NoAvatar => StatusCode::NOT_FOUND,
            AuthError::Internal(cause) => {
                tracing::error!(error = ?cause, "auth request failed");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };

        // `AuthError`'s display text is written for callers; the internal
        // variant's is a fixed string that hides the cause.
        (status, Json(ErrorResponse::new(self.0.to_string()))).into_response()
    }
}
