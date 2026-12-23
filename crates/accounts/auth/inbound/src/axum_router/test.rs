use std::sync::atomic::{AtomicUsize, Ordering};

use std::sync::Arc as StdArc;

use auth_core::models::{
    AppSession, Avatar, DeletedAccount, LoginAttempt, LoginStart, SessionToken, SignedIn,
};
use axum::{
    Extension,
    body::Body,
    http::{
        Request,
        header::{COOKIE, LOCATION, SET_COOKIE},
    },
    middleware::from_fn_with_state,
};
use serde_json::{Value, json};
use tower::ServiceExt;
use user_id::UserId;

use super::*;

const USER_ID: &str = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
const SESSION_TOKEN: &str = "session-token-1";

/// The code the fake hands the desktop app, and the verifier that redeems it.
const APP_CODE: &str = "app-code-0123456789-0123456789-0123456789ab";
const APP_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const APP_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn ada() -> anyhow::Result<User> {
    Ok(User {
        id: UserId(USER_ID.parse()?),
        email: "ada@example.com".to_owned(),
        name: "Ada Lovelace".to_owned(),
        avatar_updated_at: None,
    })
}

/// When the fake's stored picture was set.
fn picture_time() -> anyhow::Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339("2026-12-15T10:00:00Z")?.with_timezone(&Utc))
}

/// A service with fixed answers: the code decides how a sign-in ends, and
/// only [`SESSION_TOKEN`] is a live session.
#[derive(Default)]
struct FakeService {
    sign_outs: AtomicUsize,
    /// Every account the service was asked to delete.
    deleted: std::sync::Mutex<Vec<UserId>>,
    /// Every rename the service was asked for.
    renames: std::sync::Mutex<Vec<(UserId, String)>>,
    /// The stored picture, if any.
    avatar: std::sync::Mutex<Option<Vec<u8>>>,
}

impl AuthService for FakeService {
    fn begin_login(&self) -> Result<LoginStart, AuthError> {
        let attempt = LoginAttempt::generate()?;

        Ok(LoginStart {
            authorization_url: format!("https://provider.test/auth?state={}", attempt.state()),
            attempt,
        })
    }

    async fn complete_login(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> Result<SignedIn, AuthError> {
        if !attempt.state_matches(returned_state) {
            return Err(AuthError::LoginRejected);
        }

        match code {
            "good-code" => Ok(SignedIn {
                user: ada()?,
                session_token: SessionToken::from_presented(SESSION_TOKEN),
            }),
            "unverified-code" => Err(AuthError::UnverifiedEmail),
            "outage-code" => Err(AuthError::Internal(anyhow::anyhow!("google is down"))),
            _ => Err(AuthError::LoginRejected),
        }
    }

    async fn authenticate(&self, token: &SessionToken) -> Result<User, AuthError> {
        if token.as_str() == SESSION_TOKEN {
            Ok(ada()?)
        } else {
            Err(AuthError::Unauthenticated)
        }
    }

    async fn sign_out(&self, _token: &SessionToken) -> Result<(), AuthError> {
        self.sign_outs.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn rename(&self, user: UserId, name: DisplayName) -> Result<User, AuthError> {
        self.renames
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push((user, name.as_str().to_owned()));

        Ok(User {
            name: name.as_str().to_owned(),
            ..ada()?
        })
    }

    async fn set_avatar(&self, _user: UserId, upload: Vec<u8>) -> Result<User, AuthError> {
        if !upload.starts_with(b"\x89PNG") {
            return Err(AuthError::InvalidAvatar("not a picture"));
        }

        *self
            .avatar
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))? = Some(upload);

        Ok(User {
            avatar_updated_at: Some(picture_time()?),
            ..ada()?
        })
    }

    async fn avatar(&self, _user: UserId) -> Result<Avatar, AuthError> {
        self.avatar
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .clone()
            .map(Avatar::from_processed_png)
            .ok_or(AuthError::NoAvatar)
    }

    async fn delete_account(&self, user: UserId) -> Result<DeletedAccount, AuthError> {
        self.deleted
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push(user);
        Ok(DeletedAccount {
            google_access_revoked: true,
        })
    }

    async fn remove_avatar(&self, _user: UserId) -> Result<User, AuthError> {
        *self
            .avatar
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))? = None;
        Ok(ada()?)
    }

    fn begin_app_login(&self, challenge: AppChallenge) -> Result<LoginStart, AuthError> {
        let attempt = LoginAttempt::generate_for_app(challenge)?;

        Ok(LoginStart {
            authorization_url: format!("https://provider.test/auth?state={}", attempt.state()),
            attempt,
        })
    }

    async fn complete_app_login(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> Result<AppSignInCode, AuthError> {
        if attempt.app_challenge().is_none() || !attempt.state_matches(returned_state) {
            return Err(AuthError::LoginRejected);
        }

        match code {
            "good-code" => AppSignInCode::from_presented(APP_CODE)
                .ok_or_else(|| AuthError::Internal(anyhow::anyhow!("bad test code"))),
            "unverified-code" => Err(AuthError::UnverifiedEmail),
            "outage-code" => Err(AuthError::Internal(anyhow::anyhow!("google is down"))),
            _ => Err(AuthError::LoginRejected),
        }
    }

    async fn redeem_app_sign_in(
        &self,
        code: &AppSignInCode,
        verifier: &str,
    ) -> Result<AppSession, AuthError> {
        if code.as_str() == APP_CODE && verifier == APP_VERIFIER {
            Ok(AppSession {
                token: SessionToken::from_presented(SESSION_TOKEN),
                expires_at: picture_time()?,
            })
        } else {
            Err(AuthError::LoginRejected)
        }
    }
}

struct Reply {
    status: StatusCode,
    location: Option<String>,
    set_cookies: Vec<String>,
    clear_site_data: Option<String>,
    body: Value,
}

impl Reply {
    /// The `Set-Cookie` header for `name`, if the response set one.
    fn cookie(&self, name: &str) -> Option<&str> {
        self.set_cookies
            .iter()
            .map(String::as_str)
            .find(|cookie| cookie.starts_with(&format!("{name}=")))
    }
}

async fn send_to(router: Router, request: Request<Body>) -> anyhow::Result<Reply> {
    let response = router.oneshot(request).await?;

    let status = response.status();
    let location = response
        .headers()
        .get(LOCATION)
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()?;
    let set_cookies = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;

    let clear_site_data = response
        .headers()
        .get("clear-site-data")
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()?;

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)?
    };

    Ok(Reply {
        status,
        location,
        set_cookies,
        clear_site_data,
        body,
    })
}

async fn send(request: Request<Body>) -> anyhow::Result<Reply> {
    let router: Router = auth_router(AuthRouterState::new(FakeService::default()));
    send_to(router, request).await
}

fn get_request(uri: &str, cookie: Option<&str>) -> anyhow::Result<Request<Body>> {
    let mut request = Request::get(uri);

    if let Some(cookie) = cookie {
        request = request.header(COOKIE, cookie);
    }

    Ok(request.body(Body::empty())?)
}

/// The attributes every auth cookie must carry.
fn assert_hardened(cookie: &str) {
    for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(cookie.contains(attribute), "{cookie:?} lacks {attribute}");
    }
    assert!(!cookie.contains("Domain"), "{cookie:?} sets a Domain");
}

/// Start a sign-in and return the login cookie pair and the attempt's state.
async fn started_login() -> anyhow::Result<(String, String)> {
    let reply = send(get_request("/auth/google/login", None)?).await?;

    let cookie = reply
        .cookie(cookies::LOGIN_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("no login cookie"))?;
    let pair = cookie
        .split(';')
        .next()
        .ok_or_else(|| anyhow::anyhow!("empty cookie"))?
        .to_owned();
    let state = reply
        .location
        .as_deref()
        .and_then(|location| location.split("state=").nth(1))
        .ok_or_else(|| anyhow::anyhow!("no state in the redirect"))?
        .to_owned();

    Ok((pair, state))
}

#[tokio::test]
async fn login_redirects_to_the_provider_and_remembers_the_attempt() -> anyhow::Result<()> {
    let reply = send(get_request("/auth/google/login", None)?).await?;

    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert!(
        reply
            .location
            .as_deref()
            .is_some_and(|location| location.starts_with("https://provider.test/auth?state="))
    );

    let cookie = reply
        .cookie(cookies::LOGIN_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("no login cookie"))?;
    assert_hardened(cookie);
    assert!(cookie.contains("Max-Age=600"));
    Ok(())
}

#[tokio::test]
async fn a_good_callback_opens_a_session_and_returns_to_the_app() -> anyhow::Result<()> {
    let (login_cookie, state) = started_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?code=good-code&state={state}"),
        Some(&login_cookie),
    )?)
    .await?;

    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(reply.location.as_deref(), Some("/"));

    let session = reply
        .cookie(cookies::SESSION_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("no session cookie"))?;
    assert!(session.starts_with(&format!("{}={SESSION_TOKEN};", cookies::SESSION_COOKIE)));
    assert_hardened(session);
    assert!(session.contains("Max-Age=604800"));

    // The attempt is spent: its cookie is cleared.
    let login = reply
        .cookie(cookies::LOGIN_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("login cookie not cleared"))?;
    assert!(login.contains("Max-Age=0"));
    assert_hardened(login);
    Ok(())
}

#[tokio::test]
async fn a_callback_without_the_login_cookie_fails() -> anyhow::Result<()> {
    let (_login_cookie, state) = started_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?code=good-code&state={state}"),
        None,
    )?)
    .await?;

    assert_eq!(reply.location.as_deref(), Some("/?signin=failed"));
    assert!(reply.cookie(cookies::SESSION_COOKIE).is_none());
    Ok(())
}

#[tokio::test]
async fn a_callback_with_another_attempts_state_fails() -> anyhow::Result<()> {
    let (login_cookie, _state) = started_login().await?;
    let (_other_cookie, other_state) = started_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?code=good-code&state={other_state}"),
        Some(&login_cookie),
    )?)
    .await?;

    assert_eq!(reply.location.as_deref(), Some("/?signin=failed"));
    assert!(reply.cookie(cookies::SESSION_COOKIE).is_none());
    Ok(())
}

#[tokio::test]
async fn a_cancelled_sign_in_fails_and_clears_the_attempt() -> anyhow::Result<()> {
    let (login_cookie, state) = started_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?error=access_denied&state={state}"),
        Some(&login_cookie),
    )?)
    .await?;

    assert_eq!(reply.location.as_deref(), Some("/?signin=failed"));
    assert!(reply.cookie(cookies::SESSION_COOKIE).is_none());
    assert!(
        reply
            .cookie(cookies::LOGIN_COOKIE)
            .is_some_and(|cookie| cookie.contains("Max-Age=0"))
    );
    Ok(())
}

#[tokio::test]
async fn an_unverified_email_gets_its_own_explanation() -> anyhow::Result<()> {
    let (login_cookie, state) = started_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?code=unverified-code&state={state}"),
        Some(&login_cookie),
    )?)
    .await?;

    assert_eq!(reply.location.as_deref(), Some("/?signin=unverified"));
    assert!(reply.cookie(cookies::SESSION_COOKIE).is_none());
    Ok(())
}

#[tokio::test]
async fn an_outage_during_sign_in_redirects_instead_of_showing_json() -> anyhow::Result<()> {
    let (login_cookie, state) = started_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?code=outage-code&state={state}"),
        Some(&login_cookie),
    )?)
    .await?;

    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(reply.location.as_deref(), Some("/?signin=failed"));
    Ok(())
}

#[tokio::test]
async fn me_returns_the_signed_in_user() -> anyhow::Result<()> {
    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);

    let reply = send(get_request("/auth/me", Some(&cookie))?).await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.body,
        json!({ "id": USER_ID, "email": "ada@example.com", "name": "Ada Lovelace", "avatar_updated_at": null })
    );
    Ok(())
}

#[tokio::test]
async fn me_is_401_without_a_live_session() -> anyhow::Result<()> {
    let no_cookie = send(get_request("/auth/me", None)?).await?;
    assert_eq!(no_cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_cookie.body, json!({ "message": "sign in to continue" }));

    let stale = format!("{}=expired-or-made-up", cookies::SESSION_COOKIE);
    let stale_cookie = send(get_request("/auth/me", Some(&stale))?).await?;
    assert_eq!(stale_cookie.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

fn patch_me(body: &str, cookie: Option<&str>) -> anyhow::Result<Request<Body>> {
    let mut request = Request::patch("/auth/me").header("content-type", "application/json");

    if let Some(cookie) = cookie {
        request = request.header(COOKIE, cookie);
    }

    Ok(request.body(Body::from(body.to_owned()))?)
}

#[tokio::test]
async fn a_signed_in_user_can_change_their_name() -> anyhow::Result<()> {
    let service = StdArc::new(FakeService::default());
    let router: Router = auth_router(AuthRouterState {
        service: StdArc::clone(&service),
    });
    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);

    let reply = send_to(
        router,
        patch_me(r#"{"name": "  Countess Lovelace  "}"#, Some(&cookie))?,
    )
    .await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.body,
        json!({ "id": USER_ID, "email": "ada@example.com", "name": "Countess Lovelace", "avatar_updated_at": null })
    );
    // Renamed as the caller, with the trimmed name.
    assert_eq!(
        *service
            .renames
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        [(UserId(USER_ID.parse()?), "Countess Lovelace".to_owned())]
    );
    Ok(())
}

#[tokio::test]
async fn an_invalid_name_is_422_and_nothing_changes() -> anyhow::Result<()> {
    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);
    let too_long = format!(r#"{{"name": "{}"}}"#, "a".repeat(101));

    for body in [
        r#"{"name": ""}"#,
        r#"{"name": "   "}"#,
        r#"{"name": "Ada\nLovelace"}"#,
        too_long.as_str(),
    ] {
        let service = StdArc::new(FakeService::default());
        let router: Router = auth_router(AuthRouterState {
            service: StdArc::clone(&service),
        });

        let reply = send_to(router, patch_me(body, Some(&cookie))?).await?;

        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert!(reply.body["message"].is_string(), "{body}");
        assert!(
            service
                .renames
                .lock()
                .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
                .is_empty()
        );
    }
    Ok(())
}

#[tokio::test]
async fn renaming_needs_a_live_session_and_a_readable_body() -> anyhow::Result<()> {
    let no_session = send(patch_me(r#"{"name": "Mallory"}"#, None)?).await?;
    assert_eq!(no_session.status, StatusCode::UNAUTHORIZED);

    let stale = format!("{}=expired-or-made-up", cookies::SESSION_COOKIE);
    let stale_session = send(patch_me(r#"{"name": "Mallory"}"#, Some(&stale))?).await?;
    assert_eq!(stale_session.status, StatusCode::UNAUTHORIZED);

    // Someone signed out learns nothing about the body.
    let malformed_signed_out = send(patch_me("not json", None)?).await?;
    assert_eq!(malformed_signed_out.status, StatusCode::UNAUTHORIZED);

    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);
    let malformed = send(patch_me("not json", Some(&cookie))?).await?;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert!(malformed.body["message"].is_string());
    Ok(())
}

fn avatar_request(
    method: &str,
    body: &[u8],
    cookie: Option<&str>,
) -> anyhow::Result<Request<Body>> {
    let mut request = Request::builder().method(method).uri("/auth/me/avatar");

    if let Some(cookie) = cookie {
        request = request.header(COOKIE, cookie);
    }

    Ok(request.body(Body::from(body.to_vec()))?)
}

#[tokio::test]
async fn a_picture_can_be_set_shown_and_removed() -> anyhow::Result<()> {
    let service = StdArc::new(FakeService::default());
    let router = || -> Router {
        auth_router(AuthRouterState {
            service: StdArc::clone(&service),
        })
    };
    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);

    let none = router()
        .oneshot(avatar_request("GET", b"", Some(&cookie))?)
        .await?;
    assert_eq!(none.status(), StatusCode::NOT_FOUND);

    let set = send_to(
        router(),
        avatar_request("PUT", b"\x89PNG pixels", Some(&cookie))?,
    )
    .await?;
    assert_eq!(set.status, StatusCode::OK);
    assert_eq!(set.body["avatar_updated_at"], "2026-12-15T10:00:00Z");

    let shown = router()
        .oneshot(avatar_request("GET", b"", Some(&cookie))?)
        .await?;
    assert_eq!(shown.status(), StatusCode::OK);
    let headers = shown.headers().clone();
    assert_eq!(headers[CONTENT_TYPE], "image/png");
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(
        headers[CONTENT_SECURITY_POLICY],
        "default-src 'none'; sandbox"
    );
    assert_eq!(headers["cross-origin-resource-policy"], "same-origin");
    let bytes = axum::body::to_bytes(shown.into_body(), usize::MAX).await?;
    assert_eq!(&bytes[..], b"\x89PNG pixels");

    let removed = send_to(router(), avatar_request("DELETE", b"", Some(&cookie))?).await?;
    assert_eq!(removed.status, StatusCode::OK);
    assert_eq!(removed.body["avatar_updated_at"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn a_picture_that_is_not_one_is_422() -> anyhow::Result<()> {
    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);

    let reply = send(avatar_request(
        "PUT",
        b"<svg onload=alert(1)>",
        Some(&cookie),
    )?)
    .await?;

    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.body, json!({ "message": "not a picture" }));
    Ok(())
}

#[tokio::test]
async fn pictures_need_a_live_session() -> anyhow::Result<()> {
    let stale = format!("{}=expired-or-made-up", cookies::SESSION_COOKIE);

    for (method, body) in [("PUT", &b"\x89PNG"[..]), ("GET", b""), ("DELETE", b"")] {
        for cookie in [None, Some(stale.as_str())] {
            let reply = send(avatar_request(method, body, cookie)?).await?;
            assert_eq!(
                reply.status,
                StatusCode::UNAUTHORIZED,
                "{method} {cookie:?}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn logout_ends_the_session_and_clears_the_cookie() -> anyhow::Result<()> {
    let state = AuthRouterState::new(FakeService::default());
    let service = Arc::clone(&state.service);
    let router: Router = auth_router(state);
    let request = Request::post("/auth/logout")
        .header(
            COOKIE,
            format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE),
        )
        .body(Body::empty())?;

    let reply = send_to(router, request).await?;

    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert_eq!(service.sign_outs.load(Ordering::SeqCst), 1);

    let cookie = reply
        .cookie(cookies::SESSION_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("session cookie not cleared"))?;
    assert!(cookie.contains("Max-Age=0"));
    assert_hardened(cookie);
    Ok(())
}

#[tokio::test]
async fn logout_without_a_session_still_succeeds() -> anyhow::Result<()> {
    let reply = send(Request::post("/auth/logout").body(Body::empty())?).await?;

    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    Ok(())
}

#[tokio::test]
async fn deleting_the_account_ends_the_session_and_clears_the_browser() -> anyhow::Result<()> {
    let state = AuthRouterState::new(FakeService::default());
    let service = Arc::clone(&state.service);
    let router: Router = auth_router(state);
    let request = Request::delete("/auth/me")
        .header(
            COOKIE,
            format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE),
        )
        .body(Body::empty())?;

    let reply = send_to(router, request).await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, json!({ "google_access_revoked": true }));
    assert_eq!(
        *service
            .deleted
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        [UserId(USER_ID.parse()?)]
    );
    let cookie = reply
        .cookie(cookies::SESSION_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("session cookie not cleared"))?;
    assert!(cookie.contains("Max-Age=0"));
    assert_hardened(cookie);
    assert_eq!(
        reply.clear_site_data.as_deref(),
        Some("\"cookies\", \"storage\"")
    );
    Ok(())
}

#[tokio::test]
async fn deleting_needs_a_signed_in_session() -> anyhow::Result<()> {
    let state = AuthRouterState::new(FakeService::default());
    let service = Arc::clone(&state.service);
    let router: Router = auth_router(state);

    let reply = send_to(router, Request::delete("/auth/me").body(Body::empty())?).await?;

    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(
        service
            .deleted
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    Ok(())
}

/// A router with one route behind [`require_user`] that echoes the caller.
fn guarded_router() -> Router {
    let state = AuthRouterState::new(FakeService::default());

    Router::new()
        .route(
            "/whoami",
            get(|Extension(user): Extension<UserId>| async move { Json(json!({ "id": user.0 })) }),
        )
        .layer(from_fn_with_state(state, require_user::<FakeService>))
}

#[tokio::test]
async fn require_user_tells_the_handler_who_is_calling() -> anyhow::Result<()> {
    let cookie = format!("{}={SESSION_TOKEN}", cookies::SESSION_COOKIE);

    let reply = send_to(guarded_router(), get_request("/whoami", Some(&cookie))?).await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, json!({ "id": USER_ID }));
    Ok(())
}

#[tokio::test]
async fn require_user_stops_requests_without_a_live_session() -> anyhow::Result<()> {
    let no_cookie = send_to(guarded_router(), get_request("/whoami", None)?).await?;
    assert_eq!(no_cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_cookie.body, json!({ "message": "sign in to continue" }));

    let stale = format!("{}=made-up", cookies::SESSION_COOKIE);
    let stale_cookie = send_to(guarded_router(), get_request("/whoami", Some(&stale))?).await?;
    assert_eq!(stale_cookie.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

// ---- The desktop app's sign-in ------------------------------------------

/// Start a desktop sign-in and return the login cookie pair and the state.
async fn started_app_login() -> anyhow::Result<(String, String)> {
    let reply = send(get_request(
        &format!("/auth/app/start?challenge={APP_CHALLENGE}"),
        None,
    )?)
    .await?;

    let pair = reply
        .cookie(cookies::LOGIN_COOKIE)
        .and_then(|cookie| cookie.split(';').next())
        .ok_or_else(|| anyhow::anyhow!("no login cookie"))?
        .to_owned();
    let state = reply
        .location
        .as_deref()
        .and_then(|location| location.split("state=").nth(1))
        .ok_or_else(|| anyhow::anyhow!("no state in the redirect"))?
        .to_owned();

    Ok((pair, state))
}

#[tokio::test]
async fn an_app_sign_in_starts_at_the_provider_with_the_challenge_remembered() -> anyhow::Result<()>
{
    let reply = send(get_request(
        &format!("/auth/app/start?challenge={APP_CHALLENGE}"),
        None,
    )?)
    .await?;

    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert!(
        reply
            .location
            .as_deref()
            .is_some_and(|location| location.starts_with("https://provider.test/auth?state="))
    );
    let cookie = reply
        .cookie(cookies::LOGIN_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("no login cookie"))?;
    assert_hardened(cookie);
    assert!(cookie.contains(APP_CHALLENGE));
    Ok(())
}

#[tokio::test]
async fn an_app_sign_in_without_a_good_challenge_goes_back_to_the_app() -> anyhow::Result<()> {
    for uri in [
        "/auth/app/start",
        "/auth/app/start?challenge=short",
        "/auth/app/start?challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw%2BcM",
    ] {
        let reply = send(get_request(uri, None)?).await?;

        assert_eq!(reply.status, StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(
            reply.location.as_deref(),
            Some("/desktop/signed-in#error=failed"),
            "{uri}"
        );
        assert!(reply.cookie(cookies::LOGIN_COOKIE).is_none(), "{uri}");
    }
    Ok(())
}

#[tokio::test]
async fn an_app_callback_hands_a_code_to_the_app_and_no_session_to_the_browser()
-> anyhow::Result<()> {
    let (login_cookie, state) = started_app_login().await?;

    let reply = send(get_request(
        &format!("/oauth/callback?code=good-code&state={state}"),
        Some(&login_cookie),
    )?)
    .await?;

    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(
        reply.location.as_deref(),
        Some(format!("/desktop/signed-in#code={APP_CODE}").as_str())
    );
    assert!(reply.cookie(cookies::SESSION_COOKIE).is_none());
    let login = reply
        .cookie(cookies::LOGIN_COOKIE)
        .ok_or_else(|| anyhow::anyhow!("login cookie not cleared"))?;
    assert!(login.contains("Max-Age=0"));
    Ok(())
}

#[tokio::test]
async fn a_failed_app_callback_tells_the_app_why() -> anyhow::Result<()> {
    for (code, expected) in [
        ("unverified-code", "/desktop/signed-in#error=unverified"),
        ("outage-code", "/desktop/signed-in#error=failed"),
        ("bad-code", "/desktop/signed-in#error=failed"),
    ] {
        let (login_cookie, state) = started_app_login().await?;

        let reply = send(get_request(
            &format!("/oauth/callback?code={code}&state={state}"),
            Some(&login_cookie),
        )?)
        .await?;

        assert_eq!(reply.location.as_deref(), Some(expected), "{code}");
        assert!(reply.cookie(cookies::SESSION_COOKIE).is_none(), "{code}");
    }

    // Cancelled at Google: no code at all.
    let (login_cookie, state) = started_app_login().await?;
    let reply = send(get_request(
        &format!("/oauth/callback?error=access_denied&state={state}"),
        Some(&login_cookie),
    )?)
    .await?;
    assert_eq!(
        reply.location.as_deref(),
        Some("/desktop/signed-in#error=failed")
    );
    Ok(())
}

fn post_token(body: &str) -> anyhow::Result<Request<Body>> {
    Ok(Request::post("/auth/app/token")
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))?)
}

#[tokio::test]
async fn the_app_trades_its_code_and_verifier_for_a_session() -> anyhow::Result<()> {
    let reply = send(post_token(&format!(
        r#"{{"code": "{APP_CODE}", "verifier": "{APP_VERIFIER}"}}"#
    ))?)
    .await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.body,
        json!({ "token": SESSION_TOKEN, "expires_at": "2026-12-15T10:00:00Z" })
    );
    // The app sets its own cookie; this answer sets none.
    assert!(reply.set_cookies.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_bad_trade_is_403_and_a_malformed_one_400() -> anyhow::Result<()> {
    let wrong_verifier = send(post_token(&format!(
        r#"{{"code": "{APP_CODE}", "verifier": "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl"}}"#
    ))?)
    .await?;
    let malformed_code = send(post_token(&format!(
        r#"{{"code": "not a code", "verifier": "{APP_VERIFIER}"}}"#
    ))?)
    .await?;
    let not_json = send(post_token("code=1")?).await?;

    assert_eq!(wrong_verifier.status, StatusCode::FORBIDDEN);
    assert_eq!(malformed_code.status, StatusCode::FORBIDDEN);
    assert!(not_json.status.is_client_error());
    assert!(wrong_verifier.body.get("token").is_none());
    Ok(())
}
