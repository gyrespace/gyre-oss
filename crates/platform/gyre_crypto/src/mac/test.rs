use super::*;

#[test]
fn a_signature_verifies_only_for_the_message_it_was_made_for() -> anyhow::Result<()> {
    let key = MacKey::random()?;

    let signature = key.sign(b"owner-1|email-7|https://example.com/logo.png");

    assert!(key.verify(b"owner-1|email-7|https://example.com/logo.png", &signature));
    assert!(!key.verify(b"owner-2|email-7|https://example.com/logo.png", &signature));
    assert!(!key.verify(b"owner-1|email-7|https://example.com/other.png", &signature));
    Ok(())
}

#[test]
fn another_key_does_not_verify_it() -> anyhow::Result<()> {
    let signature = MacKey::random()?.sign(b"message");

    assert!(!MacKey::random()?.verify(b"message", &signature));
    Ok(())
}

#[test]
fn a_signature_is_url_safe_and_a_damaged_one_is_refused() -> anyhow::Result<()> {
    let key = MacKey::random()?;
    let signature = key.sign(b"message");

    // 32 bytes are 43 base64url characters, with no padding.
    assert_eq!(signature.len(), 43);
    assert!(
        signature
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    );

    let shortened = &signature[..signature.len() - 2];
    let mut altered = signature.clone();
    altered.replace_range(0..1, if signature.starts_with('A') { "B" } else { "A" });

    for damaged in ["", "not base64 !", shortened, altered.as_str()] {
        assert!(!key.verify(b"message", damaged), "{damaged:?} verified");
    }
    Ok(())
}

/// RFC 4231, test case 2: proof that this is standard HMAC-SHA-256 and not
/// something that only agrees with itself.
#[test]
fn it_is_hmac_sha_256() -> anyhow::Result<()> {
    let key = MacKey::from_bytes(b"Jefe");
    let expected: [u8; 32] = [
        0x5b, 0xdc, 0xc1, 0x46, 0xbf, 0x60, 0x75, 0x4e, 0x6a, 0x04, 0x24, 0x26, 0x08, 0x95, 0x75,
        0xc7, 0x5a, 0x00, 0x3f, 0x08, 0x9d, 0x27, 0x39, 0x83, 0x9d, 0xec, 0x58, 0xb9, 0x64, 0xec,
        0x38, 0x43,
    ];

    assert_eq!(
        URL_SAFE_NO_PAD.decode(key.sign(b"what do ya want for nothing?"))?,
        expected
    );
    Ok(())
}

#[test]
fn the_key_does_not_show_in_debug_output() -> anyhow::Result<()> {
    assert_eq!(format!("{:?}", MacKey::random()?), "MacKey(..)");
    Ok(())
}
