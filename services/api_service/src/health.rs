//! Liveness probe, used by the container healthcheck and the reverse proxy.

use axum::{Router, routing::get};

/// Report that the service is up.
#[utoipa::path(
    get,
    path = "/health",
    tag = "health",
    operation_id = "health",
    responses((status = 200, description = "The service is up", body = String))
)]
pub async fn health_handler() -> &'static str {
    "healthy"
}

/// Build the health router.
pub fn router() -> Router {
    Router::new().route("/health", get(health_handler))
}
