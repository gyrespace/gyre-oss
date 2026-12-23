use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{Form, Json, Router, extract::State, http::StatusCode, routing::post};
use serde_json::{Value, json};

use super::*;

const CLIENT_ID: &str = "client-id.apps.googleusercontent.com";

fn id_token(claims: &Value) -> String {
    let payload = URL_SAFE_NO_PAD.encode(claims.to_string());
    format!("header.{payload}.signature")
}

fn claims_for(attempt: &LoginAttempt) -> Value {
    json!({
        "iss": "https://accounts.google.com",
        "aud": CLIENT_ID,
        "exp": Utc::now().timestamp() + 3600,
        "sub": "google-subject-1",
        "nonce": attempt.nonce(),
        "email": "ada@example.com",
        "email_verified": true,
        "name": "Ada Lovelace",
    })
}

/// What the fake token endpoint answers, and the forms it was sent.
#[derive(Clone)]
struct FakeGoogle {
    answer: (StatusCode, Value),
    received: Arc<Mutex<Vec<HashMap<String, String>>>>,
}

async fn token_endpoint(
    State(fake): State<FakeGoogle>,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    if let Ok(mut received) = fake.received.lock() {
        received.push(form);
    }

    (fake.answer.0, Json(fake.answer.1.clone()))
}

/// Start a fake token endpoint and a provider pointed at it.
async fn provider_answering(
    status: StatusCode,
    body: Value,
) -> anyhow::Result<(GoogleIdentityProvider, FakeGoogle)> {
    let fake = FakeGoogle {
        answer: (status, body),
        received: Arc::default(),
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let app = Router::new()
        .route("/token", post(token_endpoint))
        .with_state(fake.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let provider = GoogleIdentityProvider::new(GoogleConfig {
        token_endpoint: format!("http://{address}/token"),
        ..GoogleConfig::new(
            CLIENT_ID.to_owned(),
            "client-secret".to_owned(),
            "http://localhost:8090/oauth/callback".to_owned(),
        )
    })?;

    Ok((provider, fake))
}

fn validate(claims: &Value, attempt: &LoginAttempt) -> Result<GoogleIdentity, IdentityError> {
    identity_from_id_token(&id_token(claims), CLIENT_ID, attempt.nonce(), Utc::now())
}

fn rejection<T>(result: Result<T, IdentityError>) -> Option<String> {
    match result {
        Err(IdentityError::Rejected(reason)) => Some(reason),
        _ => None,
    }
}

#[test]
fn the_pkce_challenge_matches_the_rfc_7636_example() {
    // RFC 7636, Appendix B.
    assert_eq!(
        code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn the_authorization_url_carries_the_attempt_and_asks_for_identity_and_the_mailbox()
-> anyhow::Result<()> {
    let provider = GoogleIdentityProvider::new(GoogleConfig::new(
        CLIENT_ID.to_owned(),
        "client-secret".to_owned(),
        "http://localhost:8090/oauth/callback".to_owned(),
    ))?;
    let attempt = LoginAttempt::generate()?;

    let url = Url::parse(&provider.authorization_url(&attempt))?;
    let parameters: HashMap<_, _> = url.query_pairs().into_owned().collect();

    assert_eq!(url.host_str(), Some("accounts.google.com"));
    assert_eq!(url.path(), "/o/oauth2/v2/auth");
    assert_eq!(parameters["client_id"], CLIENT_ID);
    assert_eq!(
        parameters["redirect_uri"],
        "http://localhost:8090/oauth/callback"
    );
    assert_eq!(parameters["response_type"], "code");
    assert_eq!(
        parameters["scope"],
        "openid email profile https://www.googleapis.com/auth/gmail.modify"
    );
    assert_eq!(parameters["state"], attempt.state());
    assert_eq!(parameters["nonce"], attempt.nonce());
    assert_eq!(
        parameters["code_challenge"],
        code_challenge(attempt.code_verifier())
    );
    assert_eq!(parameters["code_challenge_method"], "S256");

    // The verifier and the client secret never travel through the browser.
    assert!(!url.as_str().contains(attempt.code_verifier()));
    assert!(!url.as_str().contains("client-secret"));
    Ok(())
}

#[test]
fn a_bad_redirect_url_stops_construction() {
    let provider = GoogleIdentityProvider::new(GoogleConfig::new(
        CLIENT_ID.to_owned(),
        "client-secret".to_owned(),
        "not a url".to_owned(),
    ));

    assert!(provider.is_err());
}

#[tokio::test]
async fn exchanging_a_code_returns_the_identity_in_the_id_token() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let (provider, fake) = provider_answering(
        StatusCode::OK,
        json!({
            "id_token": id_token(&claims_for(&attempt)),
            "access_token": "ya29.mail-access",
            "expires_in": 3599,
            "scope": "openid https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/gmail.modify",
        }),
    )
    .await?;

    let before = Utc::now();
    let sign_in = provider.exchange_code("the-code", &attempt).await?;
    let after = Utc::now();

    assert_eq!(
        sign_in.identity,
        GoogleIdentity {
            subject: "google-subject-1".to_owned(),
            email: "ada@example.com".to_owned(),
            email_verified: true,
            name: "Ada Lovelace".to_owned(),
        }
    );
    let grant = sign_in
        .mail_access
        .ok_or_else(|| anyhow::anyhow!("no mail access"))?;
    assert_eq!(grant.token, AccessToken::new("ya29.mail-access"));
    // Valid for as long as Google said, counted from the exchange.
    assert!(grant.expires_at >= before + chrono::Duration::seconds(3599));
    assert!(grant.expires_at <= after + chrono::Duration::seconds(3599));

    let received = fake
        .received
        .lock()
        .map_err(|_| anyhow::anyhow!("lock poisoned"))?;
    assert_eq!(received.len(), 1);
    let form = &received[0];
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "the-code");
    assert_eq!(form["code_verifier"], attempt.code_verifier());
    assert_eq!(form["client_id"], CLIENT_ID);
    assert_eq!(form["client_secret"], "client-secret");
    assert_eq!(form["redirect_uri"], "http://localhost:8090/oauth/callback");
    Ok(())
}

#[tokio::test]
async fn declining_the_mail_permission_signs_in_without_mail_access() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let (provider, _fake) = provider_answering(
        StatusCode::OK,
        json!({
            "id_token": id_token(&claims_for(&attempt)),
            // Google still issues an access token; it just cannot read mail.
            "access_token": "ya29.identity-only",
            "scope": "openid https://www.googleapis.com/auth/userinfo.email",
        }),
    )
    .await?;

    let sign_in = provider.exchange_code("the-code", &attempt).await?;

    assert_eq!(sign_in.identity.email, "ada@example.com");
    assert_eq!(sign_in.mail_access, None);
    Ok(())
}

#[tokio::test]
async fn read_only_mail_access_is_not_enough() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let (provider, _fake) = provider_answering(
        StatusCode::OK,
        json!({
            "id_token": id_token(&claims_for(&attempt)),
            "access_token": "ya29.read-only",
            "expires_in": 3599,
            "scope": "openid https://www.googleapis.com/auth/gmail.readonly",
        }),
    )
    .await?;

    let sign_in = provider.exchange_code("the-code", &attempt).await?;

    assert_eq!(sign_in.mail_access, None);
    Ok(())
}

#[tokio::test]
async fn a_token_with_no_stated_lifetime_is_trusted_only_briefly() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let (provider, _fake) = provider_answering(
        StatusCode::OK,
        json!({
            "id_token": id_token(&claims_for(&attempt)),
            "access_token": "ya29.mail-access",
            "scope": "https://www.googleapis.com/auth/gmail.modify",
        }),
    )
    .await?;

    let sign_in = provider.exchange_code("the-code", &attempt).await?;

    let grant = sign_in
        .mail_access
        .ok_or_else(|| anyhow::anyhow!("no mail access"))?;
    assert!(grant.expires_at <= Utc::now() + chrono::Duration::seconds(300));
    Ok(())
}

#[tokio::test]
async fn a_refused_code_is_a_rejection_with_googles_reason() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let (provider, _fake) = provider_answering(
        StatusCode::BAD_REQUEST,
        json!({ "error": "invalid_grant", "error_description": "Bad Request" }),
    )
    .await?;

    let result = provider.exchange_code("spent-code", &attempt).await;

    assert_eq!(rejection(result).as_deref(), Some("invalid_grant"));
    Ok(())
}

#[tokio::test]
async fn a_failing_token_endpoint_is_unavailable_not_rejected() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let (provider, _fake) =
        provider_answering(StatusCode::INTERNAL_SERVER_ERROR, json!({})).await?;

    let result = provider.exchange_code("the-code", &attempt).await;

    assert!(matches!(result, Err(IdentityError::Unavailable(_))));
    Ok(())
}

#[test]
fn a_token_from_another_issuer_is_rejected() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let mut claims = claims_for(&attempt);
    claims["iss"] = json!("https://accounts.example.com");

    assert_eq!(
        rejection(validate(&claims, &attempt)).as_deref(),
        Some("the ID token was not issued by Google")
    );
    Ok(())
}

#[test]
fn a_token_for_another_application_is_rejected() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let mut claims = claims_for(&attempt);
    claims["aud"] = json!("someone-else.apps.googleusercontent.com");

    assert_eq!(
        rejection(validate(&claims, &attempt)).as_deref(),
        Some("the ID token is for another application")
    );
    Ok(())
}

#[test]
fn an_expired_token_is_rejected() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let mut claims = claims_for(&attempt);
    claims["exp"] = json!(Utc::now().timestamp() - 1);

    assert_eq!(
        rejection(validate(&claims, &attempt)).as_deref(),
        Some("the ID token has expired")
    );
    Ok(())
}

#[test]
fn a_token_for_another_attempt_is_rejected() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let other_attempt = LoginAttempt::generate()?;

    let wrong_nonce = validate(&claims_for(&other_attempt), &attempt);
    assert_eq!(
        rejection(wrong_nonce).as_deref(),
        Some("the ID token belongs to another sign-in attempt")
    );

    let mut claims = claims_for(&attempt);
    claims
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("claims are an object"))?
        .remove("nonce");
    assert!(rejection(validate(&claims, &attempt)).is_some());
    Ok(())
}

#[test]
fn garbage_is_rejected() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;

    for token in ["", "not-a-jwt", "a.!!!.c", "a.e30.c"] {
        let result = identity_from_id_token(token, CLIENT_ID, attempt.nonce(), Utc::now());
        assert!(rejection(result).is_some(), "accepted {token:?}");
    }
    Ok(())
}

#[test]
fn an_unverified_email_is_reported_not_hidden() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let mut claims = claims_for(&attempt);
    claims["email_verified"] = json!(false);

    let identity = validate(&claims, &attempt)
        .map_err(|error| anyhow::anyhow!("unexpected rejection: {error}"))?;

    assert!(!identity.email_verified);
    Ok(())
}

#[test]
fn a_missing_name_falls_back_to_the_email() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;
    let mut claims = claims_for(&attempt);
    claims
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("claims are an object"))?
        .remove("name");

    let identity = validate(&claims, &attempt)
        .map_err(|error| anyhow::anyhow!("unexpected rejection: {error}"))?;

    assert_eq!(identity.name, "ada@example.com");
    Ok(())
}
