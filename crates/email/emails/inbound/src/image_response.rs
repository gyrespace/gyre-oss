//! Serving an image that an email refers to.
//!
//! The image came from a stranger's server. The core has checked that the
//! data really is an image; this adapter makes sure a browser treats it as
//! one and as nothing else, even if someone opens its address directly
//! instead of through the email's document.

use axum::{
    http::{
        HeaderName, HeaderValue,
        header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS},
    },
    response::{IntoResponse, Response},
};
use emails_core::images::Image;

#[cfg(test)]
mod test;

/// Nothing the response holds may run or load anything, whatever it is.
const POLICY: &str = "default-src 'none'; sandbox";

/// An image is never kept: not by the browser, not by anything in between.
/// It is part of an email, and email content stays off the reader's device
/// (CASA's client-side data protection), so nothing of it is left behind
/// after signing out or deleting the account. Reopening an email fetches
/// its images again.
const CACHE_POLICY: &str = "no-store";

const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");

/// The response that serves `image`.
pub fn image_response(image: Image) -> Response {
    (
        [
            // The kind the core recognised in the data, never what the
            // sender's server called it.
            (
                CONTENT_TYPE,
                HeaderValue::from_static(image.kind.media_type()),
            ),
            // And the browser may not second-guess it.
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
            (CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY)),
            // Set here, so the API's default of `no-store` does not apply.
            (CACHE_CONTROL, HeaderValue::from_static(CACHE_POLICY)),
            // Only this app's own pages may embed it.
            (
                CROSS_ORIGIN_RESOURCE_POLICY,
                HeaderValue::from_static("same-origin"),
            ),
        ],
        image.bytes,
    )
        .into_response()
}
