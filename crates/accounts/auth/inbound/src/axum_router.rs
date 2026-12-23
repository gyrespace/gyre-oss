//! The sign-in HTTP routes and the middleware that guards other routers.
//!
//! - `GET /auth/google/login` sends the browser to Google.
//! - `GET /oauth/callback` is where Google sends it back; it opens the
//!   session and returns the browser to the app.
//! - `GET /auth/me` reports who is signed in.
//! - `PATCH /auth/me` changes their display name.
//! - `DELETE /auth/me` deletes their account and everything stored for it.
//! - `PUT`, `GET` and `DELETE /auth/me/avatar` set, show and remove their
//!   profile picture.
//! - `POST /auth/logout` ends the session.
//! - `GET /auth/app/start` starts a sign-in for the desktop app in the
//!   system browser; Google's answer comes back to `/oauth/callback` too.
//! - `POST /auth/app/token` trades the code the browser handed the desktop
//!   app, and the app's PKCE verifier, for a session.
//!
//! The login, callback and app start are page navigations, so they answer
//! with redirects, never JSON. The rest are called by the web app, and the
//! token exchange by the desktop app.

use std::sync::Arc;

use auth_core::{
    models::{AppChallenge, AppSignInCode, AuthError, DisplayName, User},
    ports::AuthService,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Query, Request, State,
        rejection::{BytesRejection, JsonRejection},
    },
    http::{
        HeaderName, HeaderValue, StatusCode,
        header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS},
    },
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Utc};
use model_error_response::ErrorResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{AuthApiError, MalformedRequest, cookies};

#[cfg(test)]
mod test;

/// Where a browser lands after signing in.
const AFTER_SIGN_IN: &str = "/";

/// Where a browser lands when sign-in fails. The web app reads the query
/// parameter to explain what happened.
const SIGN_IN_FAILED: &str = "/?signin=failed";

/// Where a browser lands when Google has not verified the account's email.
const SIGN_IN_UNVERIFIED: &str = "/?signin=unverified";

/// The web page that hands a desktop sign-in back to the app. What it hands
/// back goes after the `#`, so it never reaches a server or a log.
const APP_HAND_BACK: &str = "/desktop/signed-in";

/// Where a desktop sign-in that failed sends the browser, by reason.
fn app_hand_back_error(reason: &str) -> String {
    format!("{APP_HAND_BACK}#error={reason}")
}

/// Shared state for the auth handlers and the [`require_user`] middleware.
pub struct AuthRouterState<S> {
    service: Arc<S>,
}

impl<S> Clone for AuthRouterState<S> {
    fn clone(&self) -> Self {
        Self {
            service: Arc::clone(&self.service),
        }
    }
}

impl<S: AuthService> AuthRouterState<S> {
    /// Build the state from an auth service.
    pub fn new(service: S) -> Self {
        Self {
            service: Arc::new(service),
        }
    }
}

/// Build the auth router. Merge it at the API's root: Google's redirect URI
/// is `/oauth/callback`.
pub fn auth_router<S, T>(state: AuthRouterState<S>) -> Router<T>
where
    S: AuthService,
    T: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/auth/google/login", get(google_login::<S>))
        .route("/oauth/callback", get(google_callback::<S>))
        .route(
            "/auth/me",
            get(current_user::<S>)
                .patch(update_profile::<S>)
                .delete(delete_account::<S>),
        )
        .route(
            "/auth/me/avatar",
            get(get_avatar::<S>)
                .put(set_avatar::<S>)
                .delete(remove_avatar::<S>),
        )
        .route("/auth/logout", post(logout::<S>))
        .route("/auth/app/start", get(app_login::<S>))
        .route("/auth/app/token", post(app_token::<S>))
        .with_state(state)
}

/// Middleware that lets a request through only when it carries a valid
/// session, and tells the handlers behind it who is calling.
///
/// It puts the signed-in user's `UserId` into the request extensions;
/// handlers read it with `Extension<UserId>`. Without a valid
/// session the request is answered with 401 and never reaches a handler.
///
/// Apply it with
/// `axum::middleware::from_fn_with_state(state, require_user::<S>)`.
pub async fn require_user<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
    mut request: Request,
    next: Next,
) -> Result<Response, AuthApiError> {
    let token = cookies::session_token(&jar).ok_or(AuthError::Unauthenticated)?;
    let user = state.service.authenticate(&token).await?;

    request.extensions_mut().insert(user.id);

    Ok(next.run(request).await)
}

/// Send the browser to Google to sign in.
#[utoipa::path(
    get,
    path = "/auth/google/login",
    tag = "auth",
    operation_id = "google_login",
    responses((status = 303, description = "Redirect to Google's sign-in page"))
)]
pub async fn google_login<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
) -> Result<(CookieJar, Redirect), AuthApiError> {
    let start = state.service.begin_login()?;

    Ok((
        cookies::with_login_attempt(jar, &start.attempt),
        Redirect::to(&start.authorization_url),
    ))
}

/// What Google appends to the redirect back. On success it sends `code` and
/// `state`; when the person cancels it sends `error` instead.
#[derive(Debug, Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

/// Finish a sign-in after Google redirects the browser back.
#[utoipa::path(
    get,
    path = "/oauth/callback",
    tag = "auth",
    operation_id = "google_callback",
    params(
        ("code" = Option<String>, Query, description = "One-time code from Google"),
        ("state" = Option<String>, Query, description = "The state this browser's attempt sent"),
    ),
    responses((status = 303, description = "Redirect back to the app, signed in or not"))
)]
pub async fn google_callback<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
    Query(query): Query<CallbackQuery>,
) -> (CookieJar, Redirect) {
    let attempt = cookies::login_attempt(&jar);

    // The attempt is single-use whatever happens next.
    let jar = cookies::without_login_attempt(jar);

    // A sign-in the desktop app started ends back at the app, failed or not.
    let for_app = attempt
        .as_ref()
        .is_some_and(|attempt| attempt.app_challenge().is_some());

    // No cookie means this browser did not start a sign-in (or took too
    // long); no code means the person cancelled at Google.
    let (Some(attempt), Some(code), Some(returned_state)) = (attempt, query.code, query.state)
    else {
        let failed = if for_app {
            app_hand_back_error("failed")
        } else {
            SIGN_IN_FAILED.to_owned()
        };
        return (jar, Redirect::to(&failed));
    };

    if for_app {
        let page = match state
            .service
            .complete_app_login(&attempt, &returned_state, &code)
            .await
        {
            Ok(app_code) => format!("{APP_HAND_BACK}#code={}", app_code.as_str()),
            Err(error) => app_hand_back_error(sign_in_failure(error)),
        };
        // The browser gets no session: the app opens its own with the code.
        return (jar, Redirect::to(&page));
    }

    match state
        .service
        .complete_login(&attempt, &returned_state, &code)
        .await
    {
        Ok(signed_in) => (
            cookies::with_session(jar, &signed_in.session_token),
            Redirect::to(AFTER_SIGN_IN),
        ),
        Err(error) => {
            let page = match sign_in_failure(error) {
                "unverified" => SIGN_IN_UNVERIFIED,
                _ => SIGN_IN_FAILED,
            };
            (jar, Redirect::to(page))
        }
    }
}

/// Why a sign-in failed, in the one word the pages show it by: `unverified`
/// or `failed`. An internal cause is logged here and goes no further.
fn sign_in_failure(error: AuthError) -> &'static str {
    match error {
        AuthError::UnverifiedEmail => "unverified",
        AuthError::Internal(cause) => {
            tracing::error!(error = ?cause, "sign-in failed");
            "failed"
        }
        AuthError::LoginRejected
        | AuthError::Unauthenticated
        | AuthError::InvalidDisplayName(_)
        | AuthError::InvalidAvatar(_)
        | AuthError::NoAvatar => "failed",
    }
}

/// What the desktop app sends to start signing in.
#[derive(Debug, Deserialize)]
pub struct AppLoginQuery {
    challenge: Option<String>,
}

/// Start a sign-in for the desktop app: the app opens this in the system
/// browser, with the S256 challenge of a PKCE verifier only it holds. The
/// browser signs in with Google as usual and ends on the page that hands
/// the app a one-time code.
#[utoipa::path(
    get,
    path = "/auth/app/start",
    tag = "auth",
    operation_id = "app_login",
    params(
        ("challenge" = String, Query, description = "base64url(SHA-256(verifier)): 43 characters"),
    ),
    responses((status = 303, description = "Redirect to Google's sign-in page, or back to the app when the challenge is malformed"))
)]
pub async fn app_login<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
    Query(query): Query<AppLoginQuery>,
) -> (CookieJar, Redirect) {
    let Some(challenge) = query.challenge.as_deref().and_then(AppChallenge::parse) else {
        return (jar, Redirect::to(&app_hand_back_error("failed")));
    };

    match state.service.begin_app_login(challenge) {
        Ok(start) => (
            cookies::with_login_attempt(jar, &start.attempt),
            Redirect::to(&start.authorization_url),
        ),
        Err(error) => (
            jar,
            Redirect::to(&app_hand_back_error(sign_in_failure(error))),
        ),
    }
}

/// The desktop app's trade: the code the browser handed it and its verifier.
/// Not `Debug`: both are secrets.
#[derive(Deserialize, ToSchema)]
pub struct AppTokenRequest {
    /// The one-time code from the hand-back page.
    pub code: String,
    /// The PKCE verifier whose challenge started the sign-in.
    pub verifier: String,
}

/// A session for the desktop app.
#[derive(Serialize, ToSchema)]
pub struct AppTokenResponse {
    /// The session token, for the app to put in its window's session
    /// cookie. Never log it.
    pub token: String,
    /// When the session ends.
    pub expires_at: DateTime<Utc>,
}

/// Open a session for the desktop app. The code works once, for two
/// minutes, and only with the verifier of the challenge that started the
/// sign-in.
#[utoipa::path(
    post,
    path = "/auth/app/token",
    tag = "auth",
    operation_id = "app_token",
    request_body = AppTokenRequest,
    responses(
        (status = 200, description = "The app's new session", body = AppTokenResponse),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 403, description = "Unknown, spent or expired code, or the wrong verifier", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn app_token<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    request: Result<Json<AppTokenRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => return MalformedRequest::from(rejection).into_response(),
    };

    // A code of the wrong shape is no code of ours: refused like an unknown one.
    let Some(code) = AppSignInCode::from_presented(&request.code) else {
        return AuthApiError::from(AuthError::LoginRejected).into_response();
    };

    match state
        .service
        .redeem_app_sign_in(&code, &request.verifier)
        .await
    {
        Ok(session) => Json(AppTokenResponse {
            token: session.token.as_str().to_owned(),
            expires_at: session.expires_at,
        })
        .into_response(),
        Err(error) => AuthApiError::from(error).into_response(),
    }
}

/// The signed-in user as the API returns them.
#[derive(Debug, Serialize, ToSchema)]
pub struct UserResponse {
    /// The account's id.
    pub id: Uuid,
    /// The account's email address.
    pub email: String,
    /// The account's display name.
    pub name: String,
    /// When the profile picture was last set; absent when there is none.
    /// The picture is at `/auth/me/avatar`; put this in its address so a
    /// new picture gets a new address.
    pub avatar_updated_at: Option<DateTime<Utc>>,
}

impl From<User> for UserResponse {
    fn from(user: User) -> Self {
        Self {
            id: user.id.0,
            email: user.email,
            name: user.name,
            avatar_updated_at: user.avatar_updated_at,
        }
    }
}

/// Report who is signed in.
#[utoipa::path(
    get,
    path = "/auth/me",
    tag = "auth",
    operation_id = "current_user",
    responses(
        (status = 200, description = "The signed-in user", body = UserResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn current_user<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
) -> Result<Json<UserResponse>, AuthApiError> {
    let token = cookies::session_token(&jar).ok_or(AuthError::Unauthenticated)?;
    let user = state.service.authenticate(&token).await?;

    Ok(Json(user.into()))
}

/// The body of a profile update.
#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProfileRequest {
    /// The name to show from now on: one line, 1 to 100 characters after
    /// trimming. Later Google sign-ins keep it.
    pub name: String,
}

/// Change the signed-in user's display name.
#[utoipa::path(
    patch,
    path = "/auth/me",
    tag = "auth",
    operation_id = "update_profile",
    request_body = UpdateProfileRequest,
    responses(
        (status = 200, description = "The updated user", body = UserResponse),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 422, description = "The name is empty, too long, or not a single line", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn update_profile<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
    request: Result<Json<UpdateProfileRequest>, JsonRejection>,
) -> Response {
    // Who is asking comes first: a stranger learns nothing about what the
    // body should have been.
    let user = match cookies::session_token(&jar) {
        Some(token) => match state.service.authenticate(&token).await {
            Ok(user) => user,
            Err(error) => return AuthApiError::from(error).into_response(),
        },
        None => return AuthApiError::from(AuthError::Unauthenticated).into_response(),
    };

    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => return MalformedRequest::from(rejection).into_response(),
    };

    let renamed = match DisplayName::new(&request.name) {
        Ok(name) => state.service.rename(user.id, name).await,
        Err(error) => Err(error),
    };

    match renamed {
        Ok(user) => Json(UserResponse::from(user)).into_response(),
        Err(error) => AuthApiError::from(error).into_response(),
    }
}

/// The user the request's session belongs to.
async fn signed_in_user<S: AuthService>(
    state: &AuthRouterState<S>,
    jar: &CookieJar,
) -> Result<User, AuthApiError> {
    let token = cookies::session_token(jar).ok_or(AuthError::Unauthenticated)?;

    Ok(state.service.authenticate(&token).await?)
}

/// Set the signed-in user's profile picture.
///
/// The body is the picture itself: PNG, JPEG or WebP, at most 200 KB. It is
/// checked, cropped to a centred square and re-encoded as a 256-pixel PNG;
/// nothing else from it is kept.
#[utoipa::path(
    put,
    path = "/auth/me/avatar",
    tag = "auth",
    operation_id = "set_avatar",
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "The picture: PNG, JPEG or WebP"),
    responses(
        (status = 200, description = "The updated user", body = UserResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 413, description = "The body is larger than the API accepts", body = ErrorResponse),
        (status = 422, description = "Not a usable picture, or too large", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn set_avatar<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
    upload: Result<Bytes, BytesRejection>,
) -> Response {
    // Who is asking comes first.
    let user = match signed_in_user(&state, &jar).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };

    let upload = match upload {
        Ok(upload) => upload,
        Err(rejection) => {
            return (
                rejection.status(),
                Json(ErrorResponse::new(rejection.body_text())),
            )
                .into_response();
        }
    };

    match state.service.set_avatar(user.id, upload.to_vec()).await {
        Ok(user) => Json(UserResponse::from(user)).into_response(),
        Err(error) => AuthApiError::from(error).into_response(),
    }
}

const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");

/// The signed-in user's profile picture.
#[utoipa::path(
    get,
    path = "/auth/me/avatar",
    tag = "auth",
    operation_id = "get_avatar",
    responses(
        (status = 200, description = "The picture, a 256-pixel square PNG", body = Vec<u8>, content_type = "image/png"),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "The user has no profile picture", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_avatar<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
) -> Result<Response, AuthApiError> {
    let user = signed_in_user(&state, &jar).await?;
    let avatar = state.service.avatar(user.id).await?;

    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static("image/png")),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
            // A picture only: nothing in it may run or load anything.
            (
                CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            ),
            (
                CROSS_ORIGIN_RESOURCE_POLICY,
                HeaderValue::from_static("same-origin"),
            ),
        ],
        avatar.png().to_vec(),
    )
        .into_response())
}

/// Remove the signed-in user's profile picture.
#[utoipa::path(
    delete,
    path = "/auth/me/avatar",
    tag = "auth",
    operation_id = "remove_avatar",
    responses(
        (status = 200, description = "The updated user", body = UserResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn remove_avatar<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
) -> Result<Json<UserResponse>, AuthApiError> {
    let user = signed_in_user(&state, &jar).await?;

    Ok(Json(state.service.remove_avatar(user.id).await?.into()))
}

/// What the browser is told to forget when an account is deleted: anything
/// the app stored in it, and its cookies.
///
/// Not its cache: nothing personal is ever cached (API answers, email pages
/// and images, and profile pictures are all `no-store`; only the app's own
/// public files are), and clearing the cache makes the browser search all
/// of it before answering, which can hold the response for seconds.
const CLEAR_SITE_DATA: (HeaderName, HeaderValue) = (
    HeaderName::from_static("clear-site-data"),
    HeaderValue::from_static("\"cookies\", \"storage\""),
);

/// What deleting an account came to.
#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteAccountResponse {
    /// Whether Gyre's access in the person's Google account was withdrawn
    /// too. When `false` (Gyre no longer held a key to do it with), the
    /// person removes it in their Google account.
    pub google_access_revoked: bool,
}

/// Delete the signed-in user's account and everything stored for it,
/// withdraw Gyre's access at Google when it still can, end the session, and
/// have the browser forget what the app kept in it.
///
/// A signed-in session is all it takes: the page asks the person to confirm
/// first, and there is no second sign-in (an accepted risk, recorded in the
/// CASA register).
#[utoipa::path(
    delete,
    path = "/auth/me",
    tag = "auth",
    operation_id = "delete_account",
    responses(
        (status = 200, description = "The account and everything stored for it are gone", body = DeleteAccountResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn delete_account<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
) -> Result<
    (
        CookieJar,
        [(HeaderName, HeaderValue); 1],
        Json<DeleteAccountResponse>,
    ),
    AuthApiError,
> {
    let user = signed_in_user(&state, &jar).await?;
    let deleted = state.service.delete_account(user.id).await?;

    Ok((
        cookies::without_session(jar),
        [CLEAR_SITE_DATA],
        Json(DeleteAccountResponse {
            google_access_revoked: deleted.google_access_revoked,
        }),
    ))
}

/// End the session. Succeeds when no one is signed in.
#[utoipa::path(
    post,
    path = "/auth/logout",
    tag = "auth",
    operation_id = "logout",
    responses(
        (status = 204, description = "The session is over"),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn logout<S: AuthService>(
    State(state): State<AuthRouterState<S>>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AuthApiError> {
    if let Some(token) = cookies::session_token(&jar) {
        state.service.sign_out(&token).await?;
    }

    Ok((cookies::without_session(jar), StatusCode::NO_CONTENT))
}
