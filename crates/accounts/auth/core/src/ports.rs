//! Ports: the service inbound adapters drive, and what it requires.

use std::future::Future;

use chrono::{DateTime, Utc};
use user_id::UserId;

use crate::models::{
    AppChallenge, AppSession, AppSignInCode, AppSignInCodeHash, AuthError, Avatar, DeletedAccount,
    DisplayName, GoogleIdentity, GoogleSignIn, IdentityError, LoginAttempt, LoginStart, MailGrant,
    PendingAppSignIn, SessionToken, SessionTokenHash, SignedIn, User,
};

/// The sign-in and session use cases. Inbound adapters call this trait.
pub trait AuthService: Send + Sync + 'static {
    /// Start a sign-in: create the attempt's secrets and the Google URL to
    /// send the browser to.
    fn begin_login(&self) -> Result<LoginStart, AuthError>;

    /// Finish a sign-in after Google redirected the browser back.
    ///
    /// `attempt` comes from the browser's login cookie; `returned_state` and
    /// `code` come from the redirect's query string. On success the account
    /// exists and a new session is open.
    fn complete_login(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> impl Future<Output = Result<SignedIn, AuthError>> + Send;

    /// Start a sign-in for the desktop app, in the system browser: like
    /// [`begin_login`](Self::begin_login), with the app's PKCE `challenge`
    /// kept in the attempt.
    fn begin_app_login(&self, challenge: AppChallenge) -> Result<LoginStart, AuthError>;

    /// Finish a sign-in the desktop app started. Like
    /// [`complete_login`](Self::complete_login), but no session is opened in
    /// the browser: the answer is a one-time code for the browser to hand
    /// the app. An attempt the app did not start is
    /// [`AuthError::LoginRejected`].
    fn complete_app_login(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> impl Future<Output = Result<AppSignInCode, AuthError>> + Send;

    /// Open a session for the desktop app with the code the browser handed
    /// it and the verifier of the challenge it started with. The code works
    /// once, whatever happens; an unknown, spent or expired code, or the
    /// wrong verifier, is [`AuthError::LoginRejected`].
    fn redeem_app_sign_in(
        &self,
        code: &AppSignInCode,
        verifier: &str,
    ) -> impl Future<Output = Result<AppSession, AuthError>> + Send;

    /// The user a session token belongs to, or
    /// [`AuthError::Unauthenticated`] when the session is unknown or expired.
    fn authenticate(
        &self,
        token: &SessionToken,
    ) -> impl Future<Output = Result<User, AuthError>> + Send;

    /// End a session. Ending one that does not exist succeeds.
    fn sign_out(&self, token: &SessionToken) -> impl Future<Output = Result<(), AuthError>> + Send;

    /// Show `name` for `user` from now on, in place of the name Google
    /// reports; later sign-ins keep it. Returns the updated user.
    fn rename(
        &self,
        user: UserId,
        name: DisplayName,
    ) -> impl Future<Output = Result<User, AuthError>> + Send;

    /// Make `upload` the profile picture of `user`, replacing any earlier
    /// one. The upload is untrusted: it is checked and re-encoded, and
    /// refused with [`AuthError::InvalidAvatar`] if it is not a picture
    /// that can be used. Returns the updated user.
    fn set_avatar(
        &self,
        user: UserId,
        upload: Vec<u8>,
    ) -> impl Future<Output = Result<User, AuthError>> + Send;

    /// The profile picture of `user`, or [`AuthError::NoAvatar`].
    fn avatar(&self, user: UserId) -> impl Future<Output = Result<Avatar, AuthError>> + Send;

    /// Remove the profile picture of `user`, if there is one. Returns the
    /// updated user.
    fn remove_avatar(&self, user: UserId) -> impl Future<Output = Result<User, AuthError>> + Send;

    /// Delete the account of `user` and everything stored for it: every
    /// session, the copied mail, the notes, the label names and the profile
    /// picture. The mailbox is disconnected first, and Gyre's access at
    /// Google withdrawn when Gyre still holds a key to do it with; whether
    /// it was is in the answer. Deleting an account that is already gone
    /// succeeds.
    fn delete_account(
        &self,
        user: UserId,
    ) -> impl Future<Output = Result<DeletedAccount, AuthError>> + Send;
}

/// Outbound port: turning an uploaded picture into one that may be stored.
pub trait AvatarProcessor: Send + Sync + 'static {
    /// Decode `upload` as a PNG, JPEG or WebP picture, within limits on its
    /// size and dimensions, upright it, crop it to a centred square, scale
    /// it to [`AVATAR_SIZE_PX`](crate::models::AVATAR_SIZE_PX) and encode it
    /// as a new PNG. Nothing from the upload survives but the pixels.
    /// Anything else is [`AuthError::InvalidAvatar`].
    fn process(&self, upload: Vec<u8>) -> impl Future<Output = Result<Avatar, AuthError>> + Send;
}

/// Outbound port: the identity provider (Google).
pub trait IdentityProvider: Send + Sync + 'static {
    /// The provider's sign-in page for `attempt`.
    fn authorization_url(&self, attempt: &LoginAttempt) -> String;

    /// Redeem the code the provider handed the browser and return who signed
    /// in and what they granted. Implementations verify the answer is
    /// genuine, meant for this application, current, and bound to `attempt`.
    fn exchange_code(
        &self,
        code: &str,
        attempt: &LoginAttempt,
    ) -> impl Future<Output = Result<GoogleSignIn, IdentityError>> + Send;
}

/// Outbound port: told when someone signs in or out, so other features can
/// act on it without the auth service knowing them. The mailbox connection
/// and the email import hang off this.
///
/// Both calls run inside the request that caused them, so implementations
/// hand long work to a background task. Neither can fail the sign-in or the
/// sign-out: whatever goes wrong is theirs to record.
pub trait SessionListener: Send + Sync + 'static {
    /// `user` just signed in. `mail_access` is the mailbox access they
    /// granted, if any.
    fn signed_in(
        &self,
        user: UserId,
        mail_access: Option<MailGrant>,
    ) -> impl Future<Output = ()> + Send;

    /// `user` just signed out of a session.
    fn signed_out(&self, user: UserId) -> impl Future<Output = ()> + Send;

    /// `user`'s account is about to be deleted: let go of everything held
    /// for them, and withdraw Gyre's access at Google if it can. `true`
    /// when that access was withdrawn.
    fn account_deleting(&self, user: UserId) -> impl Future<Output = bool> + Send;
}

/// Outbound port: where accounts and sessions are stored.
pub trait AuthRepository: Send + Sync + 'static {
    /// Create the account for a Google identity, or refresh its email and
    /// name if it already exists.
    fn upsert_google_user(
        &self,
        identity: &GoogleIdentity,
    ) -> impl Future<Output = anyhow::Result<User>> + Send;

    /// Open a session for `user` that is valid until `expires_at`.
    fn create_session(
        &self,
        token_hash: &SessionTokenHash,
        user: UserId,
        expires_at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// The user of the session with this hash, if it expires after `now`.
    fn find_session_user(
        &self,
        token_hash: &SessionTokenHash,
        now: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<Option<User>>> + Send;

    /// Delete the session with this hash, if there is one.
    fn delete_session(
        &self,
        token_hash: &SessionTokenHash,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Set the name `user` chose. Returns the updated user, or `None` when
    /// there is no such user.
    fn set_display_name(
        &self,
        user: UserId,
        name: &DisplayName,
    ) -> impl Future<Output = anyhow::Result<Option<User>>> + Send;

    /// Store `avatar` as the profile picture of `user`, set at `at`.
    /// Returns the updated user, or `None` when there is no such user.
    fn set_avatar(
        &self,
        user: UserId,
        avatar: &Avatar,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<Option<User>>> + Send;

    /// The profile picture of `user`, if they have one.
    fn avatar(&self, user: UserId) -> impl Future<Output = anyhow::Result<Option<Avatar>>> + Send;

    /// Remove the profile picture of `user`. Returns the updated user, or
    /// `None` when there is no such user.
    fn remove_avatar(
        &self,
        user: UserId,
    ) -> impl Future<Output = anyhow::Result<Option<User>>> + Send;

    /// Delete `user` and, with it, everything stored for them: the database
    /// removes every row that belongs to the account. Deleting a user who
    /// does not exist succeeds.
    fn delete_user(&self, user: UserId) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Keep a sign-in the browser finished for the desktop app until the app
    /// redeems its code or `expires_at` passes.
    fn create_app_sign_in(
        &self,
        code_hash: &AppSignInCodeHash,
        user: UserId,
        challenge: &AppChallenge,
        expires_at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Remove the app sign-in with this code's hash and return it, expired
    /// or not: a code is spent the first time it is presented.
    fn take_app_sign_in(
        &self,
        code_hash: &AppSignInCodeHash,
    ) -> impl Future<Output = anyhow::Result<Option<PendingAppSignIn>>> + Send;

    /// Delete every app sign-in that expired at or before `now`.
    fn delete_expired_app_sign_ins(
        &self,
        now: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Delete every session that expired at or before `now`.
    fn delete_expired_sessions(
        &self,
        now: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
}
