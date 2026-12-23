//! Turning an uploaded picture into a profile picture that may be stored.
//!
//! The upload is untrusted: it could be a huge picture, a file built to
//! exhaust memory when decoded, something that only claims to be a picture,
//! or a picture carrying metadata (a photo's location, say) that should not
//! be kept. So the upload is decoded within strict limits, and what is
//! stored is a new PNG made from its pixels alone.

use std::io::Cursor;

use auth_core::{
    models::{AVATAR_SIZE_PX, AuthError, Avatar},
    ports::AvatarProcessor,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, imageops::FilterType};

#[cfg(test)]
mod test;

/// The widest and tallest picture that is decoded. Phone photos are larger
/// than this, but the web app shrinks a picture before uploading it.
const MAX_DIMENSION_PX: u32 = 4096;

/// The most memory one decode may use.
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;

/// The [`AvatarProcessor`] that uses the `image` library.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageAvatarProcessor;

impl ImageAvatarProcessor {
    /// A processor.
    pub fn new() -> Self {
        Self
    }
}

/// The refusal for anything that cannot be used.
fn unusable() -> AuthError {
    AuthError::InvalidAvatar("the picture could not be read; use a PNG, JPEG or WebP image")
}

/// The work itself, on a thread where it may take its time.
fn process(upload: &[u8]) -> Result<Avatar, AuthError> {
    let mut reader = ImageReader::new(Cursor::new(upload))
        .with_guessed_format()
        .map_err(|_| unusable())?;

    // Judged by the data, not by any name or type the upload came with.
    // Nothing else is decoded: no SVG, no formats nobody needs here.
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err(unusable());
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION_PX);
    limits.max_image_height = Some(MAX_DIMENSION_PX);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);

    let mut decoder = reader.into_decoder().map_err(|_| unusable())?;
    // A photo taken sideways says so in its metadata; honour it, since the
    // metadata itself is about to be dropped.
    let orientation = decoder.orientation().map_err(|_| unusable())?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| unusable())?;
    picture.apply_orientation(orientation);

    // A centred square of the stored size. Only pixels go into the new
    // image: no metadata, no colour profile, nothing else from the upload.
    let square = DynamicImage::ImageRgba8(
        picture
            .resize_to_fill(AVATAR_SIZE_PX, AVATAR_SIZE_PX, FilterType::Lanczos3)
            .into_rgba8(),
    );

    let mut png = Cursor::new(Vec::new());
    square
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error| AuthError::Internal(anyhow::anyhow!("failed to encode a PNG: {error}")))?;

    Ok(Avatar::from_processed_png(png.into_inner()))
}

impl AvatarProcessor for ImageAvatarProcessor {
    async fn process(&self, upload: Vec<u8>) -> Result<Avatar, AuthError> {
        // Decoding and scaling take milliseconds of CPU: off the async
        // threads, so other requests are not held up.
        tokio::task::spawn_blocking(move || process(&upload))
            .await
            .map_err(|error| AuthError::Internal(anyhow::anyhow!("picture task failed: {error}")))?
    }
}
