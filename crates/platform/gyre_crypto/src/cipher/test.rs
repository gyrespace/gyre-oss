use super::*;

/// Two distinct, valid keys (32 bytes each, base64).
const KEY_A: &str = "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=";
const KEY_B: &str = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=";

/// Where the test values "live".
const PLACE: &[u8] = b"emails|owner-1|subject|message-1";

fn cipher() -> anyhow::Result<Cipher> {
    Cipher::from_base64(KEY_A, None)
}

fn from_hex(hex: &str) -> anyhow::Result<Vec<u8>> {
    (0..hex.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&hex[i..i + 2], 16)?))
        .collect()
}

#[test]
fn a_sealed_value_opens_to_what_was_sealed() -> anyhow::Result<()> {
    let cipher = cipher()?;

    for text in ["Notes on the engine", "", "Déjeuner à midi — 日本語 🙂"] {
        let envelope = cipher.seal(text, PLACE)?;

        assert_eq!(cipher.open(&envelope, PLACE)?, text);
    }
    Ok(())
}

#[test]
fn the_envelope_does_not_contain_the_plaintext() -> anyhow::Result<()> {
    let text = "Quarterly numbers attached";

    let envelope = cipher()?.seal(text, PLACE)?;

    assert!(
        !envelope
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    );
    // version + key id + nonce + ciphertext + 16-byte tag
    assert_eq!(envelope.len(), 1 + 4 + 12 + text.len() + 16);
    assert_eq!(envelope[0], 1);
    Ok(())
}

#[test]
fn the_shortest_envelope_is_the_published_minimum() -> anyhow::Result<()> {
    // Database CHECK constraints rely on this number.
    assert_eq!(MIN_ENVELOPE_BYTES, 33);
    assert_eq!(cipher()?.seal("", PLACE)?.len(), MIN_ENVELOPE_BYTES);
    Ok(())
}

#[test]
fn sealing_the_same_value_twice_gives_different_envelopes() -> anyhow::Result<()> {
    let cipher = cipher()?;

    let first = cipher.seal("same text", PLACE)?;
    let second = cipher.seal("same text", PLACE)?;

    // A fresh nonce each time: equal plaintexts are not recognisable.
    assert_ne!(first, second);
    Ok(())
}

#[test]
fn an_altered_envelope_does_not_open() -> anyhow::Result<()> {
    let cipher = cipher()?;
    let envelope = cipher.seal("Notes on the engine", PLACE)?;

    // Flip one bit in the nonce, the ciphertext and the tag in turn.
    for index in [5, 17, envelope.len() - 1] {
        let mut altered = envelope.clone();
        altered[index] ^= 0x01;

        assert!(
            cipher.open(&altered, PLACE).is_err(),
            "byte {index} was altered unnoticed"
        );
    }
    Ok(())
}

#[test]
fn a_value_moved_to_another_place_does_not_open() -> anyhow::Result<()> {
    let cipher = cipher()?;
    let envelope = cipher.seal("Notes on the engine", PLACE)?;

    for moved in [
        b"emails|owner-2|subject|message-1".as_slice(),
        b"emails|owner-1|snippet|message-1",
        b"emails|owner-1|subject|message-2",
        b"notes|owner-1|subject|message-1",
        b"",
    ] {
        assert!(
            cipher.open(&envelope, moved).is_err(),
            "opened at {:?}",
            String::from_utf8_lossy(moved)
        );
    }
    Ok(())
}

#[test]
fn a_value_does_not_open_with_another_key() -> anyhow::Result<()> {
    let envelope = Cipher::from_base64(KEY_A, None)?.seal("secret", PLACE)?;

    let result = Cipher::from_base64(KEY_B, None)?.open(&envelope, PLACE);

    let error = result.err().map(|error| error.to_string());
    assert_eq!(
        error.as_deref(),
        Some("the stored value was encrypted with a key that is not configured")
    );
    Ok(())
}

#[test]
fn after_a_rotation_old_values_open_and_new_values_use_the_new_key() -> anyhow::Result<()> {
    let before = Cipher::from_base64(KEY_A, None)?;
    let old_envelope = before.seal("sealed before the rotation", PLACE)?;

    let after = Cipher::from_base64(KEY_B, Some(KEY_A))?;

    assert_eq!(
        after.open(&old_envelope, PLACE)?,
        "sealed before the rotation"
    );

    let new_envelope = after.seal("sealed after the rotation", PLACE)?;

    // Sealed with the new key: the old key alone can no longer open it.
    assert!(before.open(&new_envelope, PLACE).is_err());
    assert_eq!(
        Cipher::from_base64(KEY_B, None)?.open(&new_envelope, PLACE)?,
        "sealed after the rotation"
    );
    Ok(())
}

#[test]
fn garbage_is_not_an_envelope() -> anyhow::Result<()> {
    let cipher = cipher()?;

    assert!(cipher.open(b"", PLACE).is_err());
    assert!(cipher.open(b"plain text stored by mistake", PLACE).is_err());

    let mut future_version = cipher.seal("text", PLACE)?;
    future_version[0] = 2;
    assert!(cipher.open(&future_version, PLACE).is_err());
    Ok(())
}

#[test]
fn a_key_must_be_32_bytes_of_base64_and_errors_never_show_it() {
    // 16 bytes, not base64, empty.
    for bad in ["QUFBQUFBQUFBQUFBQUFBQQ==", "not base64 at all!", ""] {
        let Err(error) = Cipher::from_base64(bad, None) else {
            panic!("accepted {bad:?}");
        };

        let message = format!("{error:#}");
        assert!(
            bad.is_empty() || !message.contains(bad),
            "the error shows the key: {message}"
        );
    }

    assert!(Cipher::from_base64(KEY_A, Some("too short")).is_err());
}

#[test]
fn an_envelope_written_before_this_crate_existed_still_opens() -> anyhow::Result<()> {
    // Sealed by the code that lived in `emails_outbound` before the cipher
    // moved here, with KEY_A. The layout, the key id and the way the place
    // is authenticated must all stay as they were, or every email stored
    // before the move becomes unreadable.
    let envelope = from_hex(
        "013a1bd2b73feb5283b32fa4ff48855e4dfaf0de0b65fdb188bf7046338a962ed2081239cbc3452d8bb4bade7bee10dce89c41d4",
    )?;
    let place = b"gyre.emails.v1|0193a1b2-0000-7000-8000-00000000000a|subject_enc|18c2f0a9b3d4e5f6";

    assert_eq!(cipher()?.open(&envelope, place)?, "Notes on the engine");
    Ok(())
}
