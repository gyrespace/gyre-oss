use axum::body::Body;

use super::*;

fn request(method: Method, path: &str) -> anyhow::Result<Request> {
    Ok(Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())?)
}

#[test]
fn only_sending_a_message_gets_the_longer_time_limit() -> anyhow::Result<()> {
    assert!(is_send(&request(Method::POST, "/emails/send")?));
    assert!(is_send(&request(Method::POST, "/api/emails/send")?));

    assert!(!is_send(&request(Method::GET, "/api/emails/send")?));
    assert!(!is_send(&request(Method::POST, "/api/emails/send/x")?));
    assert!(!is_send(&request(Method::POST, "/api/notes")?));
    assert!(!is_send(&request(Method::GET, "/api/emails/123")?));
    Ok(())
}
