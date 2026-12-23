//! The HTTP application: routes, middleware and the server loop.

use std::{net::SocketAddr, time::Duration};

use anyhow::Context;
use auth_core::ports::AuthService;
use auth_inbound::axum_router::{AuthRouterState, auth_router, require_user};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request},
    http::{HeaderValue, Method, StatusCode, header::CACHE_CONTROL},
    middleware::{Next, from_fn, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::get,
};
use emails_core::ports::EmailService;
use emails_inbound::axum_router::{EmailsRouterState, emails_router};
use notes_core::ports::NoteService;
use notes_inbound::axum_router::{NotesRouterState, notes_router};
use tower_http::{
    compression::CompressionLayer,
    set_header::SetResponseHeaderLayer,
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;
use utoipa::OpenApi;

use crate::config::Config;

pub mod cross_site;

pub mod openapi_doc;
#[cfg(test)]
mod test;

/// Path prefix the reverse proxy forwards unchanged. The API is mounted both
/// here and at `/`, where the container healthcheck probes `/health` and
/// where Google's redirect lands on `/oauth/callback`.
const GATEWAY_PATH_PREFIX: &str = "/api";

/// Longest a request may take before the service answers 408.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Longest sending a message may take. Forwarding one downloads its
/// attachments from Gmail and uploads up to 25 MB; the reverse proxy waits
/// a little longer than this for the answer.
const SEND_TIMEOUT: Duration = Duration::from_secs(180);

/// Largest accepted request body. A note at its length limit fits with room
/// to spare even when every character is JSON-escaped.
const MAX_REQUEST_BODY_BYTES: usize = 256 * 1024;

/// Build the application router.
pub fn router<N, E, A>(
    notes: NotesRouterState<N>,
    emails: EmailsRouterState<E>,
    auth: AuthRouterState<A>,
) -> Router
where
    N: NoteService,
    E: EmailService,
    A: AuthService,
{
    // Notes and emails belong to a user: their routes sit behind the session
    // guard, which tells the handlers who is calling.
    let notes = notes_router(notes).layer(from_fn_with_state(auth.clone(), require_user::<A>));
    let emails = emails_router(emails).layer(from_fn_with_state(auth.clone(), require_user::<A>));
    // Which release is running is for signed-in people only: it is detail
    // about the server that a stranger has no use for.
    let version =
        crate::version::router().layer(from_fn_with_state(auth.clone(), require_user::<A>));

    let api = Router::new()
        .nest("/notes", notes)
        .nest("/emails", emails)
        .nest("/version", version)
        .merge(auth_router(auth))
        .route("/openapi.json", get(openapi_json));

    let app = hardened(api).merge(crate::health::router());

    Router::new()
        .merge(app.clone())
        .nest(GATEWAY_PATH_PREFIX, app)
}

/// Serve `app` until a shutdown signal arrives, then let in-flight requests
/// finish.
pub async fn serve(config: &Config, app: Router) -> anyhow::Result<()> {
    let address = SocketAddr::new(config.host, config.port);
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .with_context(|| format!("failed to listen on {address}"))?;

    tracing::info!(%address, "api service is up");

    axum::serve(listener, app)
        .with_graceful_shutdown(gyre_entrypoint::shutdown_signal())
        .await
        .context("server error")
}

/// Wrap the API in its cross-cutting layers. The last one added runs first,
/// so a request passes: logging, timeout, compression, the cross-site check,
/// then the body limit. Health probes stay outside so they do not flood the
/// logs.
fn hardened(api: Router) -> Router {
    api.layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
        .layer(from_fn(cross_site::reject_cross_site_writes))
        // Answers are per-user: neither browsers nor proxies may store them.
        .layer(SetResponseHeaderLayer::if_not_present(
            CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(CompressionLayer::new())
        .layer(from_fn(time_limit))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(request_span)
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
}

/// Answer 408 when a request takes longer than it may: [`SEND_TIMEOUT`] for
/// sending a message, [`REQUEST_TIMEOUT`] for everything else.
async fn time_limit(request: Request, next: Next) -> Response {
    let limit = if is_send(&request) {
        SEND_TIMEOUT
    } else {
        REQUEST_TIMEOUT
    };

    match tokio::time::timeout(limit, next.run(request)).await {
        Ok(response) => response,
        Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
    }
}

/// Whether `request` sends a message: `POST /emails/send`, at the root or
/// under the gateway prefix.
fn is_send(request: &Request) -> bool {
    let path = request.uri().path();

    request.method() == Method::POST
        && (path == "/emails/send" || path == format!("{GATEWAY_PATH_PREFIX}/emails/send"))
}

/// The span every request is logged under. It records the path but never the
/// query string: Google's redirect carries a one-time code there.
fn request_span(request: &Request) -> tracing::Span {
    tracing::info_span!(
        "request",
        method = %request.method(),
        path = request.uri().path(),
    )
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(openapi_doc::ApiDoc::openapi())
}
