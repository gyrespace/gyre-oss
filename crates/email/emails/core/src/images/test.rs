use uuid::Uuid;

use super::*;

fn links() -> anyhow::Result<ImageLinks> {
    Ok(ImageLinks::new(MacKey::random()?))
}

fn url(raw: &str) -> anyhow::Result<ImageUrl> {
    ImageUrl::parse(raw).ok_or_else(|| anyhow::anyhow!("{raw:?} is not an image address"))
}

/// The `u` and `s` values of a reference.
fn parts(reference: &ImageReference) -> anyhow::Result<(&str, &str)> {
    reference
        .as_str()
        .strip_prefix("image?u=")
        .and_then(|rest| rest.split_once("&s="))
        .ok_or_else(|| anyhow::anyhow!("unexpected reference: {reference:?}"))
}

#[test]
fn http_and_https_addresses_are_image_addresses() -> anyhow::Result<()> {
    assert_eq!(
        url("https://cdn.example/logo.png?v=2&size=large")?.as_str(),
        "https://cdn.example/logo.png?v=2&size=large"
    );
    assert_eq!(
        url("  HTTP://cdn.example/a.gif ")?.as_str(),
        "HTTP://cdn.example/a.gif"
    );
    Ok(())
}

#[test]
fn an_address_without_a_scheme_is_taken_as_https() -> anyhow::Result<()> {
    assert_eq!(
        url("//cdn.example/banner.png")?.as_str(),
        "https://cdn.example/banner.png"
    );
    Ok(())
}

#[test]
fn anything_else_is_not_an_image_address() {
    let too_long = format!("https://cdn.example/{}", "a".repeat(MAX_IMAGE_URL_BYTES));

    for raw in [
        "",
        "logo.png",
        "/images/logo.png",
        "cid:logo@example.com",
        "data:image/png;base64,iVBORw0KGgo=",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ftp://example.com/logo.png",
        "gopher://example.com/",
        "https://",
        "https://cdn.example/a\nb.png",
        "https://cdn.example/a\u{0}.png",
        too_long.as_str(),
    ] {
        assert_eq!(ImageUrl::parse(raw), None, "{raw:?} was accepted");
    }
}

#[test]
fn a_reference_resolves_to_the_address_it_was_made_for() -> anyhow::Result<()> {
    let links = links()?;
    let (owner, email) = (UserId(Uuid::now_v7()), EmailId(Uuid::now_v7()));
    let address = url("https://cdn.example/logo.png?id=42&x=a b")?;

    let reference = links.reference(owner, email, &address);
    let (encoded, signature) = parts(&reference)?;

    assert_eq!(
        links.resolve(owner, email, encoded, signature),
        Some(address)
    );
    Ok(())
}

#[test]
fn only_the_exact_form_of_a_reference_has_that_form() {
    assert!(ImageReference::has_form("image?u=aHR0cHM6Ly9h&s=c2ln-_"));

    for value in [
        "",
        "image",
        "image?u=&s=",
        "image?u=abc",
        "image?u=abc&s=",
        "image?u=&s=abc",
        " image?u=abc&s=def",
        "image?u=abc&s=def ",
        "/image?u=abc&s=def",
        "../image?u=abc&s=def",
        "image?u=abc&s=def&x=1",
        "image?u=a/b&s=def",
        "image?u=abc&s=d%2Fef",
        "/api/auth/logout",
        "html",
    ] {
        assert!(!ImageReference::has_form(value), "{value:?} passed");
    }
}

#[test]
fn a_reference_holds_nothing_that_needs_escaping_in_an_address() -> anyhow::Result<()> {
    let reference = links()?.reference(
        UserId(Uuid::now_v7()),
        EmailId(Uuid::now_v7()),
        &url("https://cdn.example/a.png?x=1&y=\"<2>\"#frag")?,
    );
    let (encoded, signature) = parts(&reference)?;

    assert!(ImageReference::has_form(reference.as_str()));

    for value in [encoded, signature] {
        assert!(
            value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{value:?} is not URL-safe"
        );
    }
    Ok(())
}

#[test]
fn a_reference_does_not_work_for_another_person_email_or_address() -> anyhow::Result<()> {
    let links = links()?;
    let (owner, email) = (UserId(Uuid::now_v7()), EmailId(Uuid::now_v7()));
    let reference = links.reference(owner, email, &url("https://cdn.example/logo.png")?);
    let (encoded, signature) = parts(&reference)?;

    let someone_else = UserId(Uuid::now_v7());
    let another_email = EmailId(Uuid::now_v7());
    let another_address = URL_SAFE_NO_PAD.encode("http://169.254.169.254/latest/meta-data/");

    assert_eq!(links.resolve(someone_else, email, encoded, signature), None);
    assert_eq!(
        links.resolve(owner, another_email, encoded, signature),
        None
    );
    assert_eq!(
        links.resolve(owner, email, &another_address, signature),
        None
    );
    Ok(())
}

#[test]
fn a_reference_nobody_signed_is_refused() -> anyhow::Result<()> {
    let links = links()?;
    let (owner, email) = (UserId(Uuid::now_v7()), EmailId(Uuid::now_v7()));
    let encoded = URL_SAFE_NO_PAD.encode("https://cdn.example/logo.png");

    // Signed by a different key: another process, or a guess.
    let foreign = ImageLinks::new(MacKey::random()?).reference(
        owner,
        email,
        &url("https://cdn.example/logo.png")?,
    );
    let (_, foreign_signature) = parts(&foreign)?;

    for signature in ["", "AAAA", "not base64 !", foreign_signature] {
        assert_eq!(
            links.resolve(owner, email, &encoded, signature),
            None,
            "{signature:?} was accepted"
        );
    }

    assert_eq!(links.resolve(owner, email, "not base64 !", "AAAA"), None);
    Ok(())
}

#[test]
fn images_are_recognised_by_their_own_data() {
    let webp = b"RIFF\x24\x00\x00\x00WEBPVP8 ";
    let avif = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00";

    assert_eq!(
        ImageType::sniff(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"),
        Some(ImageType::Png)
    );
    assert_eq!(
        ImageType::sniff(&[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]),
        Some(ImageType::Jpeg)
    );
    assert_eq!(
        ImageType::sniff(b"GIF89a\x01\x00\x01\x00"),
        Some(ImageType::Gif)
    );
    assert_eq!(
        ImageType::sniff(b"GIF87a\x01\x00\x01\x00"),
        Some(ImageType::Gif)
    );
    assert_eq!(ImageType::sniff(webp), Some(ImageType::Webp));
    assert_eq!(ImageType::sniff(avif), Some(ImageType::Avif));
}

#[test]
fn anything_that_is_not_one_of_those_images_is_not_an_image() {
    for bytes in [
        &b""[..],
        b"\x89PN",
        b"<!doctype html><script>alert(1)</script>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>",
        b"<?xml version=\"1.0\"?><svg/>",
        b"{\"secret\": \"internal\"}",
        b"RIFF\x24\x00\x00\x00WAVEfmt ",
        b"\x00\x00\x00\x1cftypisom\x00\x00\x00\x00",
        b"GIF90a",
    ] {
        assert_eq!(
            ImageType::sniff(bytes),
            None,
            "{bytes:?} passed as an image"
        );
    }
}

#[test]
fn each_kind_is_served_under_its_own_media_type() {
    assert_eq!(ImageType::Png.media_type(), "image/png");
    assert_eq!(ImageType::Jpeg.media_type(), "image/jpeg");
    assert_eq!(ImageType::Gif.media_type(), "image/gif");
    assert_eq!(ImageType::Webp.media_type(), "image/webp");
    assert_eq!(ImageType::Avif.media_type(), "image/avif");
}
