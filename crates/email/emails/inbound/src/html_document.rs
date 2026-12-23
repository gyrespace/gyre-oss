//! Serving an email's HTML version as a document of its own.
//!
//! The web app shows it in an `<iframe>`. The markup has already been
//! sanitized by the core; this adapter adds the other two layers:
//!
//! - **A sandbox.** The document may not run scripts, submit forms or
//!   navigate the page that frames it. It keeps its origin only so the
//!   framing page can measure its height; with scripts off, that origin
//!   gives the content nothing to use.
//! - **A content security policy** that allows inline styles and nothing
//!   else: no scripts, no fonts, no frames, no connections. Images load
//!   only from inside the message or from this app, which is where the
//!   core pointed every remote image. The reader's browser never contacts
//!   a sender's server.
//!
//! The policy travels as a response header, so it holds even if someone
//! opens the address directly instead of through the frame.

use axum::{
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS},
    },
    response::{IntoResponse, Response},
};
use emails_core::html::SafeHtml;

#[cfg(test)]
mod test;

/// What the document may do, whatever its images policy.
const SANDBOX: &str = "sandbox allow-same-origin allow-popups allow-popups-to-escape-sandbox";

/// The policy for every document. `img-src 'self'` is for the image
/// references the core writes, which resolve to this app's image route.
const POLICY: &str = "sandbox allow-same-origin allow-popups allow-popups-to-escape-sandbox; \
     default-src 'none'; style-src 'unsafe-inline'; img-src data: 'self'; \
     frame-ancestors 'self'; base-uri 'none'; form-action 'none'";

/// Styles for the page around the email's own markup: a readable default
/// for mail that brings no styling, and limits that stop wide content from
/// breaking out of the frame. Emails are written for a light background, so
/// the page is light whatever the app's theme.
const PAGE_STYLE: &str = "\
html { color-scheme: light; }\
body { margin: 0; padding: 16px; background: #ffffff; color: #1f2937; \
font-family: system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif; \
font-size: 15px; line-height: 1.55; overflow-wrap: anywhere; }\
img { max-width: 100%; height: auto; }\
table { max-width: 100%; }\
pre { white-space: pre-wrap; }\
a { color: #0369a1; }\
blockquote { margin: 0 0 0 0.75em; padding-left: 0.75em; \
border-left: 2px solid #cbd5e1; color: #475569; }";

fn page(body: &str) -> String {
    format!(
        "<!doctype html>\
         <html lang=\"en\">\
         <head>\
         <meta charset=\"utf-8\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <title>Message</title>\
         <style>{PAGE_STYLE}</style>\
         </head>\
         <body>{body}</body>\
         </html>"
    )
}

fn respond(status: StatusCode, document: String) -> Response {
    debug_assert!(POLICY.starts_with(SANDBOX));

    (
        status,
        [
            (
                CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            ),
            (CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY)),
            // Clicking a link must not tell the destination this page's
            // address, which names the email.
            (REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        document,
    )
        .into_response()
}

/// The response that shows `html`.
pub fn email_document(html: &SafeHtml) -> Response {
    respond(StatusCode::OK, page(html.as_str()))
}

/// A response for when the document cannot be shown. The frame displays
/// whatever it is given, so the explanation has to be a page too, under the
/// same policy. `message` is fixed text chosen by this adapter, never
/// anything from the email.
pub fn error_document(status: StatusCode, message: &'static str) -> Response {
    respond(status, page(&format!("<p>{message}</p>")))
}
