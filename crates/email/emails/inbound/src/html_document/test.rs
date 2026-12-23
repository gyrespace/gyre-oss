use super::*;

async fn parts(response: Response) -> anyhow::Result<(StatusCode, String, String, String)> {
    let status = response.status();
    let header = |name| -> anyhow::Result<String> {
        Ok(response
            .headers()
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("missing header"))?
            .to_str()?
            .to_owned())
    };
    let policy = header(CONTENT_SECURITY_POLICY)?;
    let content_type = header(CONTENT_TYPE)?;

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;

    Ok((
        status,
        content_type,
        policy,
        String::from_utf8(bytes.to_vec())?,
    ))
}

fn directives(policy: &str) -> Vec<&str> {
    policy.split(';').map(str::trim).collect()
}

#[tokio::test]
async fn the_document_wraps_the_sanitized_markup_in_a_page() -> anyhow::Result<()> {
    let html = SafeHtml::sanitize("<p>Hello <b>Ada</b></p>", |_| None);

    let (status, content_type, _policy, body) = parts(email_document(&html)).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type, "text/html; charset=utf-8");
    assert!(body.starts_with("<!doctype html>"));
    assert!(body.contains("<body><p>Hello <b>Ada</b></p></body>"));
    assert!(body.contains(r#"<meta name="referrer" content="no-referrer">"#));
    Ok(())
}

#[tokio::test]
async fn images_load_from_the_message_or_this_app_and_nowhere_else() -> anyhow::Result<()> {
    let html = SafeHtml::sanitize("<p>Hi</p>", |_| None);

    let (_, _, policy, _) = parts(email_document(&html)).await?;
    let directives = directives(&policy);

    assert!(directives.contains(&"default-src 'none'"));
    assert!(directives.contains(&"img-src data: 'self'"));
    // No sender's server is reachable from the document, for anything.
    assert!(!policy.contains("https:"));
    assert!(!policy.contains("http:"));
    assert!(!policy.contains('*'));
    Ok(())
}

#[tokio::test]
async fn every_document_is_sandboxed_without_scripts_or_forms() -> anyhow::Result<()> {
    let html = SafeHtml::sanitize("<p>Hi</p>", |_| None);
    let documents = [
        email_document(&html),
        error_document(StatusCode::NOT_FOUND, "Gone."),
    ];

    for document in documents {
        let referrer = document.headers().get(REFERRER_POLICY).cloned();
        let sniffing = document.headers().get(X_CONTENT_TYPE_OPTIONS).cloned();
        let (_, _, policy, _) = parts(document).await?;
        let directives = directives(&policy);

        let sandbox = directives
            .iter()
            .find(|directive| directive.starts_with("sandbox"))
            .ok_or_else(|| anyhow::anyhow!("no sandbox directive"))?;
        assert!(!sandbox.contains("allow-scripts"));
        assert!(!sandbox.contains("allow-forms"));
        assert!(!sandbox.contains("allow-top-navigation"));

        // No script source is allowed by any directive.
        assert!(!policy.contains("script-src"));
        assert!(directives.contains(&"default-src 'none'"));
        assert!(directives.contains(&"form-action 'none'"));
        assert!(directives.contains(&"base-uri 'none'"));
        // Only this app may frame it.
        assert!(directives.contains(&"frame-ancestors 'self'"));

        assert_eq!(
            referrer.as_ref().map(|v| v.as_bytes()),
            Some(&b"no-referrer"[..])
        );
        assert_eq!(
            sniffing.as_ref().map(|v| v.as_bytes()),
            Some(&b"nosniff"[..])
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_error_is_a_page_with_the_given_status() -> anyhow::Result<()> {
    let (status, content_type, _, body) =
        parts(error_document(StatusCode::CONFLICT, "Reconnect Gmail.")).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type, "text/html; charset=utf-8");
    assert!(body.contains("<p>Reconnect Gmail.</p>"));
    Ok(())
}
