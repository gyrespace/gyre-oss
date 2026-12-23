//! Refuses state-changing requests that another site made a browser send.
//!
//! Sessions ride on a cookie, so a page on another site could try to make a
//! signed-in browser post or delete on its behalf. Browsers label every
//! request with `Sec-Fetch-Site`; a write labelled as coming from elsewhere
//! is refused before it reaches a handler. The session cookie's
//! `SameSite=Lax` already keeps it off such requests; this is the second
//! lock, and it also covers sibling subdomains, which `SameSite` does not.
//!
//! Requests without the header (curl, servers, old browsers) pass: they carry
//! no browser's ambient cookies unless someone supplies them deliberately.

use axum::{
    Json,
    extract::Request,
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use model_error_response::ErrorResponse;

#[cfg(test)]
mod test;

const SEC_FETCH_SITE: &str = "sec-fetch-site";

/// Middleware: answer 403 to a write that a browser says came from another
/// site.
pub async fn reject_cross_site_writes(request: Request, next: Next) -> Response {
    let is_read = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );

    // `same-origin` is the app itself; `none` is the user typing the address.
    let from_elsewhere = request
        .headers()
        .get(SEC_FETCH_SITE)
        .is_some_and(|site| site != "same-origin" && site != "none");

    if !is_read && from_elsewhere {
        return (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("cross-site request refused")),
        )
            .into_response();
    }

    next.run(request).await
}
