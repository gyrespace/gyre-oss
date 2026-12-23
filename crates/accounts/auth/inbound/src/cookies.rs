//! The two cookies sign-in uses.
//!
//! Both carry the `__Host-` prefix, which makes browsers enforce `Secure`,
//! `Path=/` and no `Domain`: another site, or a sibling subdomain, cannot
//! plant or overwrite them. Both are `HttpOnly`, so page scripts never see
//! them, and `SameSite=Lax`, so they are sent when Google redirects the
//! browser back but not on cross-site subrequests or form posts.
//!
//! Browsers accept `Secure` cookies over plain HTTP only for `localhost`;
//! anywhere else the app must be served over HTTPS for sign-in to work.

use auth_core::{
    models::{LoginAttempt, SessionToken},
    service::{LOGIN_ATTEMPT_LIFETIME, SESSION_LIFETIME},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};

/// Holds the session token of a signed-in browser.
pub const SESSION_COOKIE: &str = "__Host-gyre_session";

/// Holds a sign-in attempt's secrets while the browser is at Google.
pub const LOGIN_COOKIE: &str = "__Host-gyre_login";

fn hardened(name: &'static str, value: String, max_age_seconds: i64) -> Cookie<'static> {
    Cookie::build((name, value))
        .path("/")
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Lax)
        .max_age(cookie::time::Duration::seconds(max_age_seconds))
        .build()
}

/// A cookie that makes the browser forget `name`. It repeats the attributes
/// the `__Host-` prefix demands, or the browser would ignore it.
fn expired(name: &'static str) -> Cookie<'static> {
    hardened(name, String::new(), 0)
}

/// The session token the browser presented, if any.
pub fn session_token(jar: &CookieJar) -> Option<SessionToken> {
    jar.get(SESSION_COOKIE)
        .map(|cookie| SessionToken::from_presented(cookie.value()))
}

/// The sign-in attempt the browser is carrying, if it is one we wrote.
pub fn login_attempt(jar: &CookieJar) -> Option<LoginAttempt> {
    jar.get(LOGIN_COOKIE)
        .and_then(|cookie| LoginAttempt::from_cookie_value(cookie.value()))
}

/// Give the browser a session.
pub fn with_session(jar: CookieJar, token: &SessionToken) -> CookieJar {
    jar.add(hardened(
        SESSION_COOKIE,
        token.as_str().to_owned(),
        SESSION_LIFETIME.num_seconds(),
    ))
}

/// Make the browser forget its session.
pub fn without_session(jar: CookieJar) -> CookieJar {
    jar.add(expired(SESSION_COOKIE))
}

/// Remember a sign-in attempt while the browser is at Google.
pub fn with_login_attempt(jar: CookieJar, attempt: &LoginAttempt) -> CookieJar {
    jar.add(hardened(
        LOGIN_COOKIE,
        attempt.to_cookie_value(),
        LOGIN_ATTEMPT_LIFETIME.num_seconds(),
    ))
}

/// Forget the sign-in attempt: it is single-use.
pub fn without_login_attempt(jar: CookieJar) -> CookieJar {
    jar.add(expired(LOGIN_COOKIE))
}
