//! Users, sessions, login attempts and errors.

use std::fmt;

use chrono::{DateTime, Utc};
use gyre_crypto::secrets::{constant_time_eq, pkce_s256, random_secret, sha256};
use user_id::UserId;

/// A person with an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// The account's id.
    pub id: UserId,
    /// The email address Google reported at the last sign-in.
    pub email: String,
    /// The name to show: the one the person chose, or else the one Google
    /// reported at the last sign-in.
    pub name: String,
    /// When the person last set a profile picture, if they have one. It
    /// changes with every new picture, so it can tell a browser that the
    /// old one is stale.
    pub avatar_updated_at: Option<DateTime<Utc>>,
}

/// The largest upload accepted as a profile picture, in bytes. The web app
/// shrinks a picture before sending it, so this is far more than it needs;
/// it also fits within the API's limit on any request body.
pub const MAX_AVATAR_UPLOAD_BYTES: usize = 200 * 1024;

/// The width and height of a stored profile picture, in pixels.
pub const AVATAR_SIZE_PX: u32 = 256;

/// A profile picture as stored and served: a square PNG of
/// [`AVATAR_SIZE_PX`] pixels that this service encoded itself. Only an
/// [`AvatarProcessor`](crate::ports::AvatarProcessor) makes one from an
/// upload, and only storage hands one back.
#[derive(Clone, PartialEq, Eq)]
pub struct Avatar(Vec<u8>);

impl Avatar {
    /// Wrap PNG data this service produced: from the processor, or as read
    /// back from storage, which only ever holds processed pictures.
    pub fn from_processed_png(png: Vec<u8>) -> Self {
        Self(png)
    }

    /// The PNG data.
    pub fn png(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Avatar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Avatar({} bytes)", self.0.len())
    }
}

/// The longest display name a person may choose, in characters.
pub const MAX_DISPLAY_NAME_CHARS: usize = 100;

/// A display name a person chose: trimmed, not empty, at most
/// [`MAX_DISPLAY_NAME_CHARS`] characters, on one line and free of control
/// characters. The only way to make one is [`DisplayName::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayName(String);

impl DisplayName {
    /// Check `raw` and keep it, trimmed.
    pub fn new(raw: &str) -> Result<Self, AuthError> {
        let name = raw.trim();

        if name.is_empty() {
            return Err(AuthError::InvalidDisplayName("enter a name"));
        }

        if name.chars().count() > MAX_DISPLAY_NAME_CHARS {
            return Err(AuthError::InvalidDisplayName(
                "the name must be at most 100 characters",
            ));
        }

        // Line breaks and other control characters, and the invisible
        // characters that reorder text, could make the name pass for
        // something it is not wherever it is shown.
        let hidden = |c: char| {
            c.is_control()
                || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
        };

        if name.chars().any(hidden) {
            return Err(AuthError::InvalidDisplayName(
                "the name must be a single line of visible text",
            ));
        }

        Ok(Self(name.to_owned()))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What Google asserted about the person who just signed in.
///
/// The outbound adapter has already checked that the assertion is genuine
/// and meant for this application; whether to accept the person is the
/// service's decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleIdentity {
    /// Google's stable id for the account. Emails can change; this cannot.
    pub subject: String,
    /// The account's email address.
    pub email: String,
    /// Whether Google has verified that the person controls `email`.
    pub email_verified: bool,
    /// The account's display name.
    pub name: String,
}

/// A Google API access token: the key to whatever the person granted beyond
/// their identity. It lives in memory for as long as the work it is for and
/// is never stored or printed.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken(String);

impl AccessToken {
    /// Wrap a token the identity provider issued.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The token itself. Call this only where it is sent to Google.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccessToken(<redacted>)")
    }
}

/// What deleting an account came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeletedAccount {
    /// Whether Gyre's access in the person's Google account was withdrawn
    /// too. When it was not, they remove it themselves in their Google
    /// account.
    pub google_access_revoked: bool,
}

/// Access to the person's mailbox, as Google granted it at sign-in: the
/// token and how long Google will honour it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailGrant {
    /// The key to the mailbox.
    pub token: AccessToken,
    /// When Google stops accepting the token: about an hour after sign-in.
    pub expires_at: DateTime<Utc>,
}

/// Everything a completed exchange with Google yields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleSignIn {
    /// Who signed in.
    pub identity: GoogleIdentity,
    /// Access to the person's mailbox, when they granted it. `None` when
    /// they signed in but declined that permission.
    pub mail_access: Option<MailGrant>,
}

/// The secret a browser presents to prove a session. Only its hash is stored.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken(String);

impl SessionToken {
    /// Create a new random token.
    pub fn generate() -> anyhow::Result<Self> {
        random_secret().map(Self)
    }

    /// Wrap a token a browser sent back.
    pub fn from_presented(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The token as it travels in the cookie.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The form the token is stored in, so a database leak reveals no usable
    /// tokens.
    pub fn hash(&self) -> SessionTokenHash {
        SessionTokenHash(sha256(self.0.as_bytes()))
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionToken(<redacted>)")
    }
}

/// SHA-256 of a [`SessionToken`]: what the session store keeps and looks up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionTokenHash(pub [u8; 32]);

/// The secrets of one sign-in in progress.
///
/// They are created when the browser is sent to Google and kept in a cookie
/// on that browser, so only the browser that started a sign-in can finish it.
///
/// An attempt the desktop app started also carries the app's
/// [`AppChallenge`]: it ends with a code for the app, not a session for the
/// browser.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginAttempt {
    state: String,
    code_verifier: String,
    nonce: String,
    app: Option<AppChallenge>,
}

impl LoginAttempt {
    /// Start a new attempt with fresh secrets.
    pub fn generate() -> anyhow::Result<Self> {
        Ok(Self {
            state: random_secret()?,
            code_verifier: random_secret()?,
            nonce: random_secret()?,
            app: None,
        })
    }

    /// Start a new attempt for the desktop app that sent `challenge`.
    pub fn generate_for_app(challenge: AppChallenge) -> anyhow::Result<Self> {
        Ok(Self {
            app: Some(challenge),
            ..Self::generate()?
        })
    }

    /// The desktop app's challenge, when the app started this attempt.
    pub fn app_challenge(&self) -> Option<&AppChallenge> {
        self.app.as_ref()
    }

    /// The OAuth `state`: Google echoes it back, tying the response to this
    /// attempt.
    pub fn state(&self) -> &str {
        &self.state
    }

    /// The PKCE verifier: proves to Google that whoever redeems the code is
    /// whoever asked for it.
    pub fn code_verifier(&self) -> &str {
        &self.code_verifier
    }

    /// The nonce Google copies into the ID token, tying the token to this
    /// attempt.
    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Whether `returned_state` is this attempt's state, compared in constant
    /// time.
    pub fn state_matches(&self, returned_state: &str) -> bool {
        constant_time_eq(self.state.as_bytes(), returned_state.as_bytes())
    }

    /// The attempt as it travels in the login cookie.
    ///
    /// The app's challenge, when there is one, is a fourth part: none of the
    /// parts can hold a `.`, as all are base64url.
    pub fn to_cookie_value(&self) -> String {
        let secrets = format!("{}.{}.{}", self.state, self.code_verifier, self.nonce);

        match &self.app {
            Some(challenge) => format!("{secrets}.{}", challenge.as_str()),
            None => secrets,
        }
    }

    /// Read an attempt back from the login cookie. `None` when the value is
    /// not one this service wrote.
    pub fn from_cookie_value(value: &str) -> Option<Self> {
        let mut parts = value.split('.');
        let state = parts.next()?;
        let code_verifier = parts.next()?;
        let nonce = parts.next()?;
        let app = match parts.next() {
            Some(challenge) => Some(AppChallenge::parse(challenge)?),
            None => None,
        };

        let well_formed = parts.next().is_none()
            && [state, code_verifier, nonce]
                .iter()
                .all(|part| !part.is_empty());

        well_formed.then(|| Self {
            state: state.to_owned(),
            code_verifier: code_verifier.to_owned(),
            nonce: nonce.to_owned(),
            app,
        })
    }
}

impl fmt::Debug for LoginAttempt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LoginAttempt(<redacted>)")
    }
}

/// Where to send the browser to sign in, and the attempt to remember for when
/// it comes back.
#[derive(Debug, Clone)]
pub struct LoginStart {
    /// Google's sign-in page, with this attempt's parameters.
    pub authorization_url: String,
    /// The attempt to keep in the browser's login cookie.
    pub attempt: LoginAttempt,
}

/// A completed sign-in.
#[derive(Debug, Clone)]
pub struct SignedIn {
    /// The account that signed in.
    pub user: User,
    /// The new session's token, to set as the session cookie.
    pub session_token: SessionToken,
}

/// Whether `value` is base64url without padding and `min..=max` long.
fn is_base64url(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The PKCE challenge the desktop app sends when it asks to sign in through
/// the system browser: base64url(SHA-256(verifier)), 43 characters. The app
/// keeps the verifier; only it can redeem the code the browser hands back.
#[derive(Clone, PartialEq, Eq)]
pub struct AppChallenge(String);

impl AppChallenge {
    /// Read a challenge the app sent. `None` unless it is the 43 base64url
    /// characters of an S256 challenge.
    pub fn parse(value: &str) -> Option<Self> {
        is_base64url(value, 43, 43).then(|| Self(value.to_owned()))
    }

    /// The challenge as it travels.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `verifier` is the one this challenge was made from, compared
    /// in constant time. A verifier is 43 to 128 base64url characters
    /// (RFC 7636); anything else answers nothing.
    pub fn is_answered_by(&self, verifier: &str) -> bool {
        is_base64url(verifier, 43, 128)
            && constant_time_eq(pkce_s256(verifier).as_bytes(), self.0.as_bytes())
    }
}

impl fmt::Debug for AppChallenge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AppChallenge(<redacted>)")
    }
}

/// The one-time code the browser hands the desktop app after signing in. With
/// the app's verifier it buys one session, once, within
/// [`APP_SIGN_IN_LIFETIME`](crate::service::APP_SIGN_IN_LIFETIME).
#[derive(Clone, PartialEq, Eq)]
pub struct AppSignInCode(String);

impl AppSignInCode {
    /// Create a new random code.
    pub fn generate() -> anyhow::Result<Self> {
        random_secret().map(Self)
    }

    /// Read a code the app presented. `None` unless it has the shape of one
    /// this service made.
    pub fn from_presented(value: &str) -> Option<Self> {
        is_base64url(value, 43, 43).then(|| Self(value.to_owned()))
    }

    /// The code as it travels to the app.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The form the code is stored in, so a database leak reveals no usable
    /// codes.
    pub fn hash(&self) -> AppSignInCodeHash {
        AppSignInCodeHash(sha256(self.0.as_bytes()))
    }
}

impl fmt::Debug for AppSignInCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AppSignInCode(<redacted>)")
    }
}

/// SHA-256 of an [`AppSignInCode`]: what the store keeps and looks up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AppSignInCodeHash(pub [u8; 32]);

/// A sign-in the browser finished for the desktop app, waiting for the app.
#[derive(Debug, Clone)]
pub struct PendingAppSignIn {
    /// Who signed in.
    pub user: UserId,
    /// The challenge the app started with.
    pub challenge: AppChallenge,
    /// When the code stops being redeemable.
    pub expires_at: DateTime<Utc>,
}

/// A session opened for the desktop app.
#[derive(Debug, Clone)]
pub struct AppSession {
    /// The session's token, for the app to put in its window's cookie.
    pub token: SessionToken,
    /// When the session ends.
    pub expires_at: DateTime<Utc>,
}

/// Why the identity provider did not vouch for a sign-in.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    /// The provider refused the code, or its answer failed validation. The
    /// sign-in is not trustworthy; the person can try again.
    #[error("the identity provider rejected the sign-in: {0}")]
    Rejected(String),

    /// The provider could not be reached or answered unexpectedly.
    #[error("the identity provider is unavailable")]
    Unavailable(#[source] anyhow::Error),
}

/// Why an auth operation failed.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// The sign-in could not be completed: the response did not belong to
    /// this browser's attempt, or Google rejected it.
    #[error("sign-in failed")]
    LoginRejected,

    /// Google has not verified the account's email address.
    #[error("the Google account's email address is not verified")]
    UnverifiedEmail,

    /// There is no valid session.
    #[error("sign in to continue")]
    Unauthenticated,

    /// A display name was refused; the text says why.
    #[error("{0}")]
    InvalidDisplayName(&'static str),

    /// An upload was refused as a profile picture; the text says why.
    #[error("{0}")]
    InvalidAvatar(&'static str),

    /// The person has no profile picture.
    #[error("no profile picture")]
    NoAvatar,

    /// Storage or another dependency failed. The cause is for logs, never for
    /// callers.
    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}
