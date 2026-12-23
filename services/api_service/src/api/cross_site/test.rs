use axum::{
    Router,
    body::Body,
    http::Request,
    middleware::from_fn,
    routing::{get, post},
};
use tower::ServiceExt;

use super::*;

async fn status_of(method: Method, site: Option<&str>) -> anyhow::Result<StatusCode> {
    let router = Router::new()
        .route("/", get(|| async { "read" }))
        .route(
            "/",
            post(|| async { "written" }).delete(|| async { "deleted" }),
        )
        .layer(from_fn(reject_cross_site_writes));

    let mut request = Request::builder().method(method).uri("/");

    if let Some(site) = site {
        request = request.header(SEC_FETCH_SITE, site);
    }

    Ok(router.oneshot(request.body(Body::empty())?).await?.status())
}

#[tokio::test]
async fn writes_from_the_app_itself_pass() -> anyhow::Result<()> {
    assert_eq!(
        status_of(Method::POST, Some("same-origin")).await?,
        StatusCode::OK
    );
    assert_eq!(
        status_of(Method::DELETE, Some("same-origin")).await?,
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn writes_from_another_site_or_subdomain_are_refused() -> anyhow::Result<()> {
    assert_eq!(
        status_of(Method::POST, Some("cross-site")).await?,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status_of(Method::DELETE, Some("same-site")).await?,
        StatusCode::FORBIDDEN
    );
    Ok(())
}

#[tokio::test]
async fn reads_pass_wherever_they_come_from() -> anyhow::Result<()> {
    // Google's redirect back to the callback is a cross-site GET.
    assert_eq!(
        status_of(Method::GET, Some("cross-site")).await?,
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn clients_that_send_no_label_pass() -> anyhow::Result<()> {
    assert_eq!(status_of(Method::POST, None).await?, StatusCode::OK);
    Ok(())
}
