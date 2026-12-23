use super::*;

#[test]
fn random_secrets_are_url_safe_long_and_all_different() -> anyhow::Result<()> {
    let secrets = [random_secret()?, random_secret()?, random_secret()?];

    for secret in &secrets {
        // 32 random bytes are 43 base64url characters, with no padding.
        assert_eq!(secret.len(), 43);
        assert!(
            secret
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{secret:?} is not URL-safe"
        );
    }

    assert_ne!(secrets[0], secrets[1]);
    assert_ne!(secrets[1], secrets[2]);
    assert_ne!(secrets[0], secrets[2]);
    Ok(())
}

#[test]
fn sha256_matches_the_published_test_vector() {
    // FIPS 180-4, the "abc" example.
    let expected = [
        0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22,
        0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00,
        0x15, 0xad,
    ];

    assert_eq!(sha256(b"abc"), expected);
}

#[test]
fn constant_time_eq_agrees_with_ordinary_equality() {
    assert!(constant_time_eq(b"same secret", b"same secret"));
    assert!(constant_time_eq(b"", b""));

    assert!(!constant_time_eq(b"same secret", b"Same secret"));
    assert!(!constant_time_eq(b"same secret", b"same secreT"));
    assert!(!constant_time_eq(b"short", b"shorter"));
    assert!(!constant_time_eq(b"secret", b""));
}

#[test]
fn pkce_challenges_match_the_rfc_7636_example() {
    // RFC 7636, appendix B.
    assert_eq!(
        pkce_s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}
