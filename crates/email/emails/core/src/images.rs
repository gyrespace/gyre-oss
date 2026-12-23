//! Images an email loads from its sender's servers.
//!
//! If the reader's browser fetched them, the sender would learn the
//! reader's network address and browser, and could set cookies. So the
//! browser never does. The email's markup is rewritten to point at Gyre
//! instead ([`ImageLinks::reference`]), and Gyre fetches each image itself
//! ([`ImageFetcher`](crate::ports::ImageFetcher)) and passes it on, if it
//! really is an image ([`ImageType::sniff`]). The sender sees a request
//! from Gyre's server and nothing about the reader.
//!
//! What this does not hide: that the image was fetched at all, and when.
//! A sender who puts a different address in every message can still tell
//! that a message was opened.
//!
//! Gyre fetches only addresses it signed itself. Without that, the image
//! route would fetch any address a signed-in person typed, which is a way
//! to probe other servers from Gyre's.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use gyre_crypto::mac::MacKey;
use user_id::UserId;

use crate::models::EmailId;

#[cfg(test)]
mod test;

/// The longest image address that is kept. Longer ones are dropped: the
/// address travels inside another address, which has its own limits.
pub const MAX_IMAGE_URL_BYTES: usize = 2048;

/// The largest image that is passed on to the reader.
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// The most remote images one email may show. The rest are dropped, so one
/// message cannot make Gyre send an unlimited number of requests.
pub const MAX_IMAGES_PER_EMAIL: usize = 200;

/// The address of an image on someone's server: `http` or `https`, of a
/// bounded length, with no control characters.
///
/// This says the address is well-formed, not that it is safe to connect
/// to. Whether the server behind it may be contacted is decided by the
/// [`ImageFetcher`](crate::ports::ImageFetcher), at the moment it connects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageUrl(String);

impl ImageUrl {
    /// Read an address as it appears in an email. Returns `None` for
    /// anything that is not a remote image address: another scheme, an
    /// address that is too long, or one with control characters in it.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();

        // An address without a scheme takes the page's, and the only page
        // an email is shown on is served over https.
        let url = match raw.strip_prefix("//") {
            Some(rest) => format!("https://{rest}"),
            None => raw.to_owned(),
        };

        let scheme_end = url.find("://")?;
        let scheme = url[..scheme_end].to_ascii_lowercase();
        let has_host = url.len() > scheme_end + 3;

        let acceptable = (scheme == "http" || scheme == "https")
            && has_host
            && url.len() <= MAX_IMAGE_URL_BYTES
            && !url.chars().any(char::is_control);

        acceptable.then_some(Self(url))
    }

    /// The address.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What replaces a remote image's address in an email's markup.
///
/// It is a relative address, `image?u=<address>&s=<signature>`, to be
/// resolved against the address of the document that shows the email.
/// Whoever serves that document serves `image` beside it, by calling
/// [`EmailService::email_image`](crate::ports::EmailService::email_image)
/// with the two values. Only [`ImageLinks::reference`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageReference(String);

impl ImageReference {
    /// The reference, as it goes into the markup.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `value` is written the way a reference is. This says nothing
    /// about who wrote it: only [`ImageLinks::resolve`] can tell a real
    /// reference from a forged one.
    pub fn has_form(value: &str) -> bool {
        let is_token = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        };

        value
            .strip_prefix("image?u=")
            .and_then(|rest| rest.split_once("&s="))
            .is_some_and(|(address, signature)| is_token(address) && is_token(signature))
    }
}

/// Builds the references that replace remote image addresses in an email,
/// and recognises them when the reader's browser asks for the image.
#[derive(Debug, Clone)]
pub struct ImageLinks {
    key: MacKey,
}

impl ImageLinks {
    /// Sign references with `key`. References stop working when the key is
    /// gone, so a key that lives as long as the process is enough: by then
    /// the page that held them has to be loaded again anyway.
    pub fn new(key: MacKey) -> Self {
        Self { key }
    }

    /// What the signature vouches for: this address, in this email, shown
    /// to this person. A reference copied to another email or another
    /// account does not verify.
    fn message(owner: UserId, email: EmailId, url: &str) -> Vec<u8> {
        format!("gyre.email-image.v1|{}|{}|{url}", owner.0, email.0).into_bytes()
    }

    /// The reference that stands in for `url` in `email` as shown to
    /// `owner`.
    pub fn reference(&self, owner: UserId, email: EmailId, url: &ImageUrl) -> ImageReference {
        let signature = self.key.sign(&Self::message(owner, email, url.as_str()));

        ImageReference(format!(
            "image?u={}&s={signature}",
            URL_SAFE_NO_PAD.encode(url.as_str())
        ))
    }

    /// The address behind a reference, if this service issued it for this
    /// email and this person. `encoded_url` and `signature` are the `u` and
    /// `s` values of the reference.
    pub fn resolve(
        &self,
        owner: UserId,
        email: EmailId,
        encoded_url: &str,
        signature: &str,
    ) -> Option<ImageUrl> {
        let url = URL_SAFE_NO_PAD.decode(encoded_url).ok()?;
        let url = String::from_utf8(url).ok()?;

        if !self
            .key
            .verify(&Self::message(owner, email, &url), signature)
        {
            return None;
        }

        // A signed address was parsed once already; parsing again keeps
        // "every `ImageUrl` is well-formed" true without relying on that.
        ImageUrl::parse(&url)
    }
}

/// The kinds of image that are passed on to the reader.
///
/// SVG is deliberately absent: it is a document that can carry scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageType {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
    /// AVIF.
    Avif,
}

impl ImageType {
    /// What kind of image `bytes` is, judged by how the data itself starts.
    ///
    /// The sender's server also says what it is sending, but it can say
    /// anything; `None` means the data is not one of the kinds above,
    /// whatever it was called.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Some(Self::Png);
        }

        if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            return Some(Self::Jpeg);
        }

        if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            return Some(Self::Gif);
        }

        if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            return Some(Self::Webp);
        }

        if bytes.len() >= 12
            && &bytes[4..8] == b"ftyp"
            && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
        {
            return Some(Self::Avif);
        }

        None
    }

    /// The media type to serve it as.
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
        }
    }
}

/// An image fetched for a reader, checked to be one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// What kind of image it is.
    pub kind: ImageType,
    /// The image data, at most [`MAX_IMAGE_BYTES`].
    pub bytes: Vec<u8>,
}

/// Why an image could not be fetched.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// The address points somewhere Gyre does not connect to: its own
    /// network, the machine it runs on, or an unusual port. The text says
    /// which rule, never the address.
    #[error("the image's address is not allowed: {0}")]
    Refused(String),

    /// The image is larger than [`MAX_IMAGE_BYTES`].
    #[error("the image is too large")]
    TooLarge,

    /// The server could not be reached or did not answer with an image.
    #[error("the image could not be fetched")]
    Unavailable(#[source] anyhow::Error),
}
