//! Google as the identity provider: OpenID Connect's authorization code flow
//! with PKCE.
//!
//! 1. [`GoogleIdentityProvider::authorization_url`] sends the browser to
//!    Google with the attempt's `state`, PKCE challenge and `nonce`.
//! 2. Google redirects the browser back with a one-time `code`.
//! 3. [`GoogleIdentityProvider::exchange_code`] redeems the code at Google's
//!    token endpoint, server to server, and reads the ID token it returns,
//!    plus the access token for the mailbox if the person granted it. The
//!    flow asks for online access only: Google issues no refresh token.

use std::time::Duration;

use anyhow::Context;
use auth_core::{
    models::{AccessToken, GoogleIdentity, GoogleSignIn, IdentityError, LoginAttempt, MailGrant},
    ports::IdentityProvider,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use gyre_crypto::secrets::sha256;
use reqwest::{StatusCode, Url};
use serde::Deserialize;

#[cfg(test)]
mod test;

const GOOGLE_AUTHORIZATION_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

/// The issuers Google puts in its ID tokens.
const GOOGLE_ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];

/// Access to the person's Gmail: read mail, and compose and send it. It
/// cannot permanently delete anything. Google classes this as a restricted
/// scope.
const GMAIL_MODIFY_SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";

/// What sign-in asks for: who the person is, and their mailbox.
const SCOPES: &str = "openid email profile https://www.googleapis.com/auth/gmail.modify";

/// How long to trust an access token when Google does not say. Google's
/// last an hour; assuming far less only means reconnecting sooner.
const DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS: i64 = 300;

/// Longest the token endpoint may take before a sign-in fails.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// The application's registration with Google and where Google lives.
#[derive(Clone)]
pub struct GoogleConfig {
    /// The OAuth client id from the Google Cloud console.
    pub client_id: String,
    /// The OAuth client secret. Never logged.
    pub client_secret: String,
    /// Where Google sends the browser back to. It must match a redirect URI
    /// registered for the client exactly.
    pub redirect_url: String,
    /// Google's sign-in page.
    pub authorization_endpoint: String,
    /// Google's code-for-token endpoint.
    pub token_endpoint: String,
}

impl GoogleConfig {
    /// A configuration that talks to Google itself.
    pub fn new(client_id: String, client_secret: String, redirect_url: String) -> Self {
        Self {
            client_id,
            client_secret,
            redirect_url,
            authorization_endpoint: GOOGLE_AUTHORIZATION_ENDPOINT.to_owned(),
            token_endpoint: GOOGLE_TOKEN_ENDPOINT.to_owned(),
        }
    }
}

/// [`IdentityProvider`] backed by Google.
#[derive(Clone)]
pub struct GoogleIdentityProvider {
    http: reqwest::Client,
    config: GoogleConfig,
}

impl GoogleIdentityProvider {
    /// Create a provider for `config`. Fails when the redirect URL or an
    /// endpoint is not a valid URL, so a misconfiguration stops startup
    /// instead of every sign-in.
    pub fn new(config: GoogleConfig) -> anyhow::Result<Self> {
        for (name, value) in [
            ("redirect URL", &config.redirect_url),
            ("authorization endpoint", &config.authorization_endpoint),
            ("token endpoint", &config.token_endpoint),
        ] {
            Url::parse(value).with_context(|| format!("the Google {name} is not a valid URL"))?;
        }

        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .context("failed to build the HTTP client")?;

        Ok(Self { http, config })
    }
}

/// The PKCE S256 challenge for a verifier: base64url(SHA-256(verifier)).
fn code_challenge(code_verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256(code_verifier.as_bytes()))
}

/// The token endpoint's answer to a successful exchange.
#[derive(Deserialize)]
struct TokenResponse {
    id_token: String,
    /// The key to whatever was granted beyond identity.
    access_token: Option<String>,
    /// How many seconds the access token stays valid.
    expires_in: Option<i64>,
    /// The scopes the person actually granted, space-separated. They can
    /// untick the mail permission on Google's consent screen.
    scope: Option<String>,
}

/// The mailbox access in a token response: present only when the person
/// granted the Gmail scope.
fn mail_access(tokens: &TokenResponse, now: DateTime<Utc>) -> Option<MailGrant> {
    let granted = tokens
        .scope
        .as_deref()
        .is_some_and(|scopes| scopes.split(' ').any(|scope| scope == GMAIL_MODIFY_SCOPE));

    if !granted {
        return None;
    }

    let lifetime = tokens
        .expires_in
        .filter(|seconds| *seconds > 0)
        .unwrap_or(DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS);

    Some(MailGrant {
        token: AccessToken::new(tokens.access_token.as_deref()?),
        expires_at: now + chrono::Duration::seconds(lifetime),
    })
}

/// The token endpoint's answer to a refused exchange.
#[derive(Deserialize)]
struct TokenErrorResponse {
    error: String,
}

/// The ID token claims this application reads.
#[derive(Deserialize)]
struct IdTokenClaims {
    iss: String,
    aud: String,
    exp: i64,
    sub: String,
    nonce: Option<String>,
    email: Option<String>,
    #[serde(default)]
    email_verified: bool,
    name: Option<String>,
}

/// Read and validate the claims of an ID token that came straight from the
/// token endpoint.
///
/// The signature is not checked, and does not need to be: OpenID Connect Core
/// §3.1.3.7 allows the TLS connection to the token endpoint to stand in for
/// it, and Google documents the same. That holds only for a token received
/// this way. Never pass this function a token that travelled through the
/// browser.
fn identity_from_id_token(
    id_token: &str,
    client_id: &str,
    expected_nonce: &str,
    now: DateTime<Utc>,
) -> Result<GoogleIdentity, IdentityError> {
    let rejected = |reason: &str| IdentityError::Rejected(reason.to_owned());

    let payload = id_token
        .split('.')
        .nth(1)
        .ok_or_else(|| rejected("the ID token is not a JWT"))?;
    let payload = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| rejected("the ID token payload is not base64url"))?;
    let claims: IdTokenClaims = serde_json::from_slice(&payload)
        .map_err(|_| rejected("the ID token payload is missing required claims"))?;

    if !GOOGLE_ISSUERS.contains(&claims.iss.as_str()) {
        return Err(rejected("the ID token was not issued by Google"));
    }

    if claims.aud != client_id {
        return Err(rejected("the ID token is for another application"));
    }

    if claims.exp <= now.timestamp() {
        return Err(rejected("the ID token has expired"));
    }

    if claims.nonce.as_deref() != Some(expected_nonce) {
        return Err(rejected("the ID token belongs to another sign-in attempt"));
    }

    let email = claims
        .email
        .ok_or_else(|| rejected("the ID token has no email"))?;

    // Google omits `name` for some accounts; fall back to the address.
    let name = claims
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| email.clone());

    Ok(GoogleIdentity {
        subject: claims.sub,
        email,
        email_verified: claims.email_verified,
        name,
    })
}

impl IdentityProvider for GoogleIdentityProvider {
    fn authorization_url(&self, attempt: &LoginAttempt) -> String {
        let challenge = code_challenge(attempt.code_verifier());
        let parameters = [
            ("client_id", self.config.client_id.as_str()),
            ("redirect_uri", self.config.redirect_url.as_str()),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("state", attempt.state()),
            ("nonce", attempt.nonce()),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            // Let people with several Google accounts pick one every time.
            ("prompt", "select_account"),
        ];

        // The endpoint was validated in `new`, so this cannot fail; if it
        // somehow does, the unusable URL fails the sign-in visibly.
        Url::parse_with_params(&self.config.authorization_endpoint, parameters)
            .map(String::from)
            .unwrap_or_default()
    }

    async fn exchange_code(
        &self,
        code: &str,
        attempt: &LoginAttempt,
    ) -> Result<GoogleSignIn, IdentityError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", attempt.code_verifier()),
            ("client_id", self.config.client_id.as_str()),
            ("client_secret", self.config.client_secret.as_str()),
            ("redirect_uri", self.config.redirect_url.as_str()),
        ];

        let response = self
            .http
            .post(&self.config.token_endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|error| {
                // `without_url` keeps the request out of the error text.
                IdentityError::Unavailable(
                    anyhow::Error::new(error.without_url()).context("token request failed"),
                )
            })?;

        let status = response.status();

        // 400 is how the endpoint refuses a code: reused, expired, or issued
        // to another client or verifier.
        if status == StatusCode::BAD_REQUEST {
            let reason = response
                .json::<TokenErrorResponse>()
                .await
                .map_or_else(|_| "bad request".to_owned(), |body| body.error);
            return Err(IdentityError::Rejected(reason));
        }

        if !status.is_success() {
            return Err(IdentityError::Unavailable(anyhow::anyhow!(
                "token endpoint answered {status}"
            )));
        }

        let tokens: TokenResponse = response.json().await.map_err(|error| {
            IdentityError::Unavailable(
                anyhow::Error::new(error.without_url()).context("unreadable token response"),
            )
        })?;

        let now = Utc::now();
        let identity = identity_from_id_token(
            &tokens.id_token,
            &self.config.client_id,
            attempt.nonce(),
            now,
        )?;

        Ok(GoogleSignIn {
            mail_access: mail_access(&tokens, now),
            identity,
        })
    }
}
