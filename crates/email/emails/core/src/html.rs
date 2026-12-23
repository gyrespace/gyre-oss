//! Making an email's HTML safe to show.
//!
//! An email's HTML is written by whoever sent it, and has to be treated as
//! hostile: it may carry scripts, forms that phish, and images whose only
//! job is to report that the message was opened. [`SafeHtml`] is what is
//! left after everything outside a small allowlist is removed, and there is
//! no other way to make one, so holding a `SafeHtml` proves the markup went
//! through [`SafeHtml::sanitize`].
//!
//! This is one of three layers. The adapter that serves the document also
//! sandboxes it and sends a content security policy that forbids scripts
//! and lets images load only from the message itself or from Gyre. Each
//! layer assumes the others might fail.
//!
//! Remote images are never left pointing at the sender's server. Each
//! address is handed to the caller, who answers with where the reader's
//! browser should load the image from instead (see
//! [`images`](crate::images)), or removes it.

use std::{
    borrow::Cow,
    collections::HashSet,
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::images::{ImageReference, ImageUrl, MAX_IMAGES_PER_EMAIL};

#[cfg(test)]
mod test;

/// Layout and presentation attributes email markup relies on, allowed on
/// every element.
const PRESENTATION_ATTRIBUTES: [&str; 12] = [
    "align",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "color",
    "dir",
    "height",
    "style",
    "valign",
    "width",
    "face",
];

/// Where a link may point. Everything else, `javascript:` included, is
/// removed. `data` is here only so embedded images survive to the filter
/// below, which removes it from everywhere else.
const URL_SCHEMES: [&str; 4] = ["http", "https", "mailto", "data"];

/// CSS that can run code or pull in other documents. An inline style that
/// mentions any of it is dropped whole. So is one with a backslash: CSS
/// escapes can spell any of these words, or `url`, without containing them.
const DANGEROUS_CSS: [&str; 6] = [
    "expression(",
    "javascript:",
    "@import",
    "behavior:",
    "-moz-binding",
    "\\",
];

/// CSS that loads an image from an address.
const CSS_IMAGE_LOADERS: [&str; 3] = ["url(", "image-set(", "image("];

fn loads_an_image(css_lowercase: &str) -> bool {
    CSS_IMAGE_LOADERS
        .iter()
        .any(|loader| css_lowercase.contains(loader))
}

/// An inline style with everything that could run code or load an image
/// removed, or `None` when nothing of it may stay.
///
/// An image a style loads would be fetched by the reader's browser straight
/// from the sender, so the declarations that load one are taken out and the
/// rest (colours, sizes, spacing) are kept.
fn safe_style(style: &str) -> Option<Cow<'_, str>> {
    let lowercase = style.to_ascii_lowercase();

    if DANGEROUS_CSS.iter().any(|css| lowercase.contains(css)) {
        return None;
    }

    if !loads_an_image(&lowercase) {
        return Some(Cow::Borrowed(style));
    }

    // Splitting on `;` can cut through a quoted string. That only ever
    // loses declarations: a piece that still loads an image is dropped
    // here, and pieces are rejoined with the `;` that separated them, so no
    // new loader can be assembled from two of them.
    let kept: Vec<&str> = style
        .split(';')
        .filter(|declaration| !loads_an_image(&declaration.to_ascii_lowercase()))
        .filter(|declaration| !declaration.trim().is_empty())
        .collect();

    if kept.is_empty() {
        None
    } else {
        Some(Cow::Owned(kept.join(";")))
    }
}

/// Decide whether one attribute that passed the allowlist stays, and with
/// what value. Returning `None` removes it.
fn keep_attribute<'a>(
    element: &str,
    attribute: &str,
    value: &'a str,
    remote_image: &(dyn Fn(&ImageUrl) -> Option<ImageReference> + Send + Sync),
    remote_images_seen: &AtomicUsize,
) -> Option<Cow<'a, str>> {
    if attribute == "style" {
        return safe_style(value);
    }

    let value_lowercase = value.to_ascii_lowercase();

    if element == "img" && attribute == "src" {
        // An image carried inside the message shows as it is.
        if value_lowercase.trim_start().starts_with("data:image/") {
            return Some(Cow::Borrowed(value));
        }

        // An image on someone's server shows only from where the caller
        // says. Anything else (an attachment reference, another kind of
        // data) is dropped.
        let url = ImageUrl::parse(value)?;

        if remote_images_seen.fetch_add(1, Ordering::Relaxed) >= MAX_IMAGES_PER_EMAIL {
            return None;
        }

        return remote_image(&url).map(|reference| Cow::Owned(reference.as_str().to_owned()));
    }

    // `data:` is for embedded images only: never a link target.
    if value_lowercase.trim_start().starts_with("data:") {
        return None;
    }

    // Only this sanitizer writes image references, and only into an
    // image's address. One that arrived in the email is somebody's attempt
    // to pass for it.
    if ImageReference::has_form(value) {
        return None;
    }

    Some(Cow::Borrowed(value))
}

/// The sanitizer's rule for relative addresses: every one is removed,
/// except an image reference, which is relative to the document on purpose.
///
/// The sanitizer applies this after [`keep_attribute`], so it sees the
/// references that function wrote. It cannot see which attribute an address
/// is in, which is why `keep_attribute` removes anything written like a
/// reference from everywhere else first.
fn only_image_references(url: &str) -> Option<Cow<'_, str>> {
    ImageReference::has_form(url).then_some(Cow::Borrowed(url))
}

/// The sanitizer's attribute filter: [`keep_attribute`] with its settings
/// bound. Written as a function so the closure gets the signature the
/// sanitizer asks for, with the result borrowing from the attribute value.
fn attribute_filter(
    remote_image: impl Fn(&ImageUrl) -> Option<ImageReference> + Send + Sync + 'static,
) -> impl for<'a> Fn(&str, &str, &'a str) -> Option<Cow<'a, str>> + Send + Sync + 'static {
    let remote_images_seen = AtomicUsize::new(0);

    move |element, attribute, value| {
        keep_attribute(
            element,
            attribute,
            value,
            &remote_image,
            &remote_images_seen,
        )
    }
}

/// An email's HTML with everything unsafe removed: a fragment, ready to be
/// placed in the body of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeHtml {
    html: String,
}

impl SafeHtml {
    /// Clean `untrusted` markup.
    ///
    /// What survives: text structure (paragraphs, headings, lists, tables,
    /// quotes), basic formatting, inline styles, links to `http`, `https`
    /// and `mailto` addresses (made to open in a new tab without telling
    /// the destination where the reader came from), and images. What is
    /// removed: scripts and event handlers, `<style>` blocks, the page's
    /// `<title>` with its text, forms and
    /// inputs, frames, embedded objects, images loaded from a style, and
    /// any link or image address with another scheme.
    ///
    /// No image is left pointing at the sender's server. For each one,
    /// `remote_image` is asked for the reference the reader's browser
    /// should load it through instead; `None` removes the image. Only the first
    /// [`MAX_IMAGES_PER_EMAIL`] are asked about, and the rest are removed.
    pub fn sanitize(
        untrusted: &str,
        remote_image: impl Fn(&ImageUrl) -> Option<ImageReference> + Send + Sync + 'static,
    ) -> Self {
        let html = ammonia::Builder::default()
            // A page title is not part of the message: Gmail never shows
            // it, so it goes with its text, as scripts and styles do.
            .add_clean_content_tags(&["title"])
            .add_tags(&["font"])
            .add_generic_attributes(&PRESENTATION_ATTRIBUTES)
            .add_tag_attributes("font", &["size"])
            .url_schemes(HashSet::from(URL_SCHEMES))
            // A relative address has nothing to be relative to in an email,
            // so none is kept, except the image references written here.
            .url_relative(ammonia::UrlRelative::Custom(Box::new(
                only_image_references,
            )))
            // Links leave the frame: a new tab that cannot reach back into
            // this one and is not told where the click came from.
            .link_rel(Some("noopener noreferrer"))
            .set_tag_attribute_value("a", "target", "_blank")
            .attribute_filter(attribute_filter(remote_image))
            .clean(untrusted)
            .to_string();

        Self { html }
    }

    /// The cleaned markup.
    pub fn as_str(&self) -> &str {
        &self.html
    }
}
