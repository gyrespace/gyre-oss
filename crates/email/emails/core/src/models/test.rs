use super::*;

fn headers(thread_id: &str, message_id: &str, references: &str) -> ThreadHeaders {
    ThreadHeaders {
        thread_id: thread_id.to_owned(),
        message_id: message_id.to_owned(),
        references: references.to_owned(),
    }
}

#[test]
fn an_answer_refers_to_the_conversation_and_the_message_it_answers() {
    let thread = ReplyThread::new(&headers(
        "18c2f0a1b2c3d4e5",
        " <m2@mail.example> ",
        "<m0@mail.example>\r\n <m1@mail.example>",
    ));

    let thread = thread.expect("a plain thread id is accepted");
    assert_eq!(thread.thread_id(), "18c2f0a1b2c3d4e5");
    assert_eq!(thread.in_reply_to(), Some("<m2@mail.example>"));
    assert_eq!(
        thread.references(),
        [
            "<m0@mail.example>",
            "<m1@mail.example>",
            "<m2@mail.example>"
        ]
    );
}

#[test]
fn the_answered_message_is_referred_to_once_and_last() {
    let thread = ReplyThread::new(&headers(
        "abc123",
        "<m1@mail.example>",
        "<m1@mail.example> <m0@mail.example>",
    ))
    .expect("valid");

    assert_eq!(
        thread.references(),
        ["<m0@mail.example>", "<m1@mail.example>"]
    );
}

#[test]
fn a_thread_id_that_is_not_plain_sends_the_answer_on_its_own() {
    for thread_id in [
        "",
        "abc def",
        "abc\r\nBcc: x",
        "abc/../def",
        &"a".repeat(65),
    ] {
        assert_eq!(ReplyThread::new(&headers(thread_id, "<m@x>", "")), None);
    }
}

#[test]
fn a_sender_cannot_smuggle_a_header_into_an_answer() {
    let thread = ReplyThread::new(&headers(
        "abc123",
        "<m1@mail.example>\r\nBcc: victim@example.com",
        "<ok@mail.example> <bad\r\nBcc: x@example.com> Bcc: <a b@c> <<x>> <> plain-id",
    ))
    .expect("the thread id is fine");

    // The forged Message-ID is dropped whole, not repaired.
    assert_eq!(thread.in_reply_to(), None);
    assert_eq!(thread.references(), ["<ok@mail.example>"]);

    for id in thread
        .in_reply_to()
        .into_iter()
        .chain(thread.references().iter().map(String::as_str))
    {
        assert!(!id.chars().any(|c| c.is_control() || c.is_whitespace()));
    }
}

#[test]
fn a_message_id_that_is_too_long_is_dropped() {
    let long = format!("<{}@x>", "a".repeat(MAX_MESSAGE_ID_CHARS));

    let thread = ReplyThread::new(&headers("abc123", &long, &long)).expect("valid");

    assert_eq!(thread.in_reply_to(), None);
    assert!(thread.references().is_empty());
}

#[test]
fn a_long_conversation_keeps_its_first_message_and_the_newest() {
    let references: Vec<String> = (0..40).map(|n| format!("<m{n}@x>")).collect();

    let thread =
        ReplyThread::new(&headers("abc123", "<m40@x>", &references.join(" "))).expect("valid");

    let kept = thread.references();
    assert_eq!(kept.len(), MAX_REFERENCES);
    assert_eq!(kept.first().map(String::as_str), Some("<m0@x>"));
    assert_eq!(kept.last().map(String::as_str), Some("<m40@x>"));
    assert_eq!(kept[1], "<m22@x>");
}

#[test]
fn a_new_message_is_in_no_thread_until_it_is_put_in_one() -> Result<(), EmailError> {
    let email = OutgoingEmail::new("ada@example.com", "Hi", "Hello")?;
    assert_eq!(email.thread(), None);

    let thread = ReplyThread::new(&headers("abc123", "<m@x>", "")).expect("valid");
    let answer = email.in_thread(thread.clone());

    assert_eq!(answer.thread(), Some(&thread));
    Ok(())
}

fn part(mime_type: &str, filename: &str, content_id: &str, inline: bool) -> MessagePart {
    MessagePart {
        mime_type: mime_type.to_owned(),
        filename: filename.to_owned(),
        content_id: content_id.to_owned(),
        inline,
        data: vec![1, 2, 3],
    }
}

#[test]
fn an_attachment_keeps_a_plain_type_and_drops_its_parameters() {
    let attachment = Attachment::new(part("Image/PNG; name=\"a.png\"", "a.png", "", false));

    assert_eq!(attachment.content_type(), "image/png");
    assert_eq!(attachment.filename(), "a.png");
    assert_eq!(attachment.content_id(), None);
    assert_eq!(attachment.data(), [1, 2, 3]);
}

#[test]
fn a_sender_cannot_smuggle_a_header_in_through_an_attachment() {
    let attachment = Attachment::new(part(
        "text/plain\r\nBcc: victim@example.com",
        "a\r\nBcc: x\".pdf",
        "<logo@x>\r\nBcc: y",
        true,
    ));

    assert_eq!(attachment.content_type(), "application/octet-stream");
    assert_eq!(attachment.filename(), "aBcc: x_.pdf");
    // The forged content id is dropped whole, and the part only attached.
    assert_eq!(attachment.content_id(), None);
}

#[test]
fn an_inline_picture_keeps_its_content_id_for_the_html_to_refer_to() {
    let inline = Attachment::new(part("image/png", "", " <logo@x> ", true));
    let attached = Attachment::new(part("image/png", "", "<logo@x>", false));

    assert_eq!(inline.content_id(), Some("logo@x"));
    assert_eq!(inline.filename(), "image");
    assert_eq!(attached.content_id(), None);
    assert_eq!(attached.filename(), "attachment");
}

#[test]
fn a_file_name_is_cut_to_its_limit() {
    let attachment = Attachment::new(part("image/png", &"é".repeat(500), "", false));

    assert_eq!(attachment.filename().chars().count(), MAX_FILENAME_CHARS);
}
