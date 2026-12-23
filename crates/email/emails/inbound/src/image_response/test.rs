use emails_core::images::ImageType;

use super::*;

#[tokio::test]
async fn an_image_is_served_as_its_own_kind_and_nothing_else() -> anyhow::Result<()> {
    let response = image_response(Image {
        kind: ImageType::Gif,
        bytes: b"GIF89a\x01\x00\x01\x00".to_vec(),
    });

    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };

    assert_eq!(header("content-type").as_deref(), Some("image/gif"));
    assert_eq!(header("x-content-type-options").as_deref(), Some("nosniff"));
    assert_eq!(
        header("content-security-policy").as_deref(),
        Some("default-src 'none'; sandbox")
    );
    assert_eq!(
        header("cross-origin-resource-policy").as_deref(),
        Some("same-origin")
    );
    // Email content is never kept on the reader's device.
    assert_eq!(header("cache-control").as_deref(), Some("no-store"));
    // Nothing the sender's server said is passed on.
    assert_eq!(header("set-cookie"), None);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    assert_eq!(&bytes[..], b"GIF89a\x01\x00\x01\x00");
    Ok(())
}
