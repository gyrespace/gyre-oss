use image::{ImageBuffer, Rgba, RgbaImage};

use super::*;

/// Encode a `width` x `height` picture, left half red and right half blue,
/// in `format`.
fn picture(width: u32, height: u32, format: ImageFormat) -> anyhow::Result<Vec<u8>> {
    let pixels: RgbaImage = ImageBuffer::from_fn(width, height, |x, _| {
        if x < width / 2 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    });

    let mut out = Cursor::new(Vec::new());
    let picture = match format {
        // JPEG has no alpha channel.
        ImageFormat::Jpeg => DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(pixels).into_rgb8()),
        _ => DynamicImage::ImageRgba8(pixels),
    };
    picture.write_to(&mut out, format)?;
    Ok(out.into_inner())
}

fn decoded(avatar: &Avatar) -> anyhow::Result<DynamicImage> {
    Ok(image::load_from_memory_with_format(
        avatar.png(),
        ImageFormat::Png,
    )?)
}

#[tokio::test]
async fn png_jpeg_and_webp_become_a_square_png_of_the_stored_size() -> anyhow::Result<()> {
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
        let upload = picture(640, 480, format)?;

        let avatar = ImageAvatarProcessor::new().process(upload).await?;

        assert!(avatar.png().starts_with(b"\x89PNG\r\n\x1a\n"), "{format:?}");
        let stored = decoded(&avatar)?;
        assert_eq!(
            (stored.width(), stored.height()),
            (AVATAR_SIZE_PX, AVATAR_SIZE_PX),
            "{format:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn the_square_is_cut_from_the_middle() -> anyhow::Result<()> {
    // Wide: red on the left, blue on the right. The middle square keeps
    // both halves, so both colours survive at its edges.
    let avatar = ImageAvatarProcessor::new()
        .process(picture(900, 300, ImageFormat::Png)?)
        .await?;
    let stored = decoded(&avatar)?.into_rgba8();

    assert_eq!(stored.get_pixel(2, 128).0[..3], [255, 0, 0]);
    assert_eq!(
        stored.get_pixel(AVATAR_SIZE_PX - 3, 128).0[..3],
        [0, 0, 255]
    );
    Ok(())
}

#[tokio::test]
async fn nothing_but_the_pixels_survives() -> anyhow::Result<()> {
    // A PNG with a text chunk after the header, the way metadata travels.
    let mut upload = picture(64, 64, ImageFormat::Png)?;
    let chunk_data = b"Comment\0GPS 51.5072 N, 0.1276 W";
    let mut chunk = (chunk_data.len() as u32).to_be_bytes().to_vec();
    chunk.extend_from_slice(b"tEXt");
    chunk.extend_from_slice(chunk_data);
    let crc = crc32(b"tEXt", chunk_data);
    chunk.extend_from_slice(&crc.to_be_bytes());
    // Right after the 8-byte signature and the 25-byte IHDR chunk.
    upload.splice(33..33, chunk);

    let avatar = ImageAvatarProcessor::new().process(upload).await?;

    let stored = avatar.png();
    assert!(!stored.windows(3).any(|w| w == b"GPS"));
    assert!(!stored.windows(4).any(|w| w == b"tEXt"));
    Ok(())
}

/// The CRC-32 a PNG chunk carries, over its type and data.
fn crc32(kind: &[u8], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in kind.iter().chain(data) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[tokio::test]
async fn anything_that_is_not_one_of_those_pictures_is_refused() -> anyhow::Result<()> {
    let gif = picture(16, 16, ImageFormat::Gif).unwrap_or_else(|_| b"GIF89a\x01\x00".to_vec());
    let mut truncated = picture(64, 64, ImageFormat::Png)?;
    truncated.truncate(60);

    for upload in [
        Vec::new(),
        b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>".to_vec(),
        b"<!doctype html><script>alert(1)</script>".to_vec(),
        b"%PDF-1.7".to_vec(),
        gif,
        truncated,
    ] {
        let result = ImageAvatarProcessor::new().process(upload).await;

        assert!(
            matches!(result, Err(AuthError::InvalidAvatar(_))),
            "{result:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_picture_too_large_to_decode_safely_is_refused() -> anyhow::Result<()> {
    // Wider than the limit, yet tiny to upload: a PNG of one colour
    // compresses to almost nothing, which is what makes this an attack.
    let upload = picture(MAX_DIMENSION_PX + 1, 8, ImageFormat::Png)?;
    assert!(upload.len() < 10_000);

    let result = ImageAvatarProcessor::new().process(upload).await;

    assert!(matches!(result, Err(AuthError::InvalidAvatar(_))));
    Ok(())
}
