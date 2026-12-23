//! Which release of the API is running, for Settings' About section.
//!
//! The answer names only Gyre's own release, never a framework's or a
//! library's, and the route sits behind the session guard: a stranger
//! learns nothing about what the server runs.

use axum::{Json, Router, routing::get};
use serde::Serialize;
use utoipa::ToSchema;

#[cfg(test)]
mod test;

/// The API's version, from the workspace's `Cargo.toml`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The commit the binary was built from, when the build was told it
/// (`GIT_SHA`, a Docker build argument).
const BUILT_FROM: Option<&str> = option_env!("GIT_SHA");

/// How many characters of a commit hash to show.
const SHORT_COMMIT_LEN: usize = 7;

/// The running API's release.
#[derive(Debug, Serialize, ToSchema)]
pub struct VersionResponse {
    /// The release version, such as `0.1.0`.
    pub version: String,
    /// The short commit hash it was built from, or `null` for a build that
    /// was not given one (a local `cargo run`).
    pub commit: Option<String>,
}

/// Report which release of the API is running.
#[utoipa::path(
    get,
    path = "/version",
    tag = "version",
    operation_id = "get_version",
    responses(
        (status = 200, description = "The running API's release", body = VersionResponse),
        (status = 401, description = "No one is signed in", body = model_error_response::ErrorResponse),
    )
)]
pub async fn get_version() -> Json<VersionResponse> {
    Json(VersionResponse {
        version: VERSION.to_owned(),
        commit: short_commit(BUILT_FROM),
    })
}

/// The first characters of `raw` when it is a commit hash, and `None`
/// otherwise: a build argument is shown only when it looks like one.
fn short_commit(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    let is_hash = (SHORT_COMMIT_LEN..=64).contains(&raw.len())
        && raw.bytes().all(|byte| byte.is_ascii_hexdigit());

    is_hash.then(|| raw[..SHORT_COMMIT_LEN].to_ascii_lowercase())
}

/// Build the version router. Nest it behind the session guard.
pub fn router() -> Router {
    Router::new().route("/", get(get_version))
}
