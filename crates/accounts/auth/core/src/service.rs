//! The auth service implementation.

use chrono::Duration;
use gyre_clock::Clock;
use user_id::UserId;

use crate::models::{
    AppChallenge, AppSession, AppSignInCode, AuthError, Avatar, DeletedAccount, DisplayName,
    IdentityError, LoginAttempt, LoginStart, MAX_AVATAR_UPLOAD_BYTES, MailGrant, SessionToken,
    SignedIn, User,
};
use crate::ports::{
    AuthRepository, AuthService, AvatarProcessor, IdentityProvider, SessionListener,
};

#[cfg(test)]
mod test;

/// How long a session lasts after sign-in. It is not extended by use: after
/// this the person signs in again.
pub const SESSION_LIFETIME: Duration = Duration::days(7);

/// How long a browser has to come back from Google before its attempt is
/// forgotten. Inbound adapters use it as the login cookie's lifetime.
pub const LOGIN_ATTEMPT_LIFETIME: Duration = Duration::minutes(10);

/// How long the desktop app has to redeem the code the browser hands it
/// after signing in. The hand-over takes a second or two; this allows for a
/// slow confirmation in the browser.
pub const APP_SIGN_IN_LIFETIME: Duration = Duration::minutes(2);

/// The auth service, generic over its dependencies so tests can swap in fakes.
pub struct AuthServiceImpl<P, R, C, L, A> {
    provider: P,
    repository: R,
    clock: C,
    listener: L,
    avatars: A,
}

impl<P, R, C, L, A> AuthServiceImpl<P, R, C, L, A> {
    /// Create a service that signs people in through `provider`, stores
    /// accounts and sessions in `repository`, tells `listener` about each
    /// sign-in and sign-out, and makes profile pictures with `avatars`.
    pub fn new(provider: P, repository: R, clock: C, listener: L, avatars: A) -> Self {
        Self {
            provider,
            repository,
            clock,
            listener,
            avatars,
        }
    }
}

impl<P, R, C, L, A> AuthServiceImpl<P, R, C, L, A>
where
    P: IdentityProvider,
    R: AuthRepository,
    C: Clock,
    L: SessionListener,
    A: AvatarProcessor,
{
    /// Check a sign-in Google sent back and find (or create) its account.
    /// Returns the account and the mailbox access the person granted.
    async fn verify_sign_in(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> Result<(User, Option<MailGrant>), AuthError> {
        // A response whose state is not this browser's was not started here:
        // refuse it before spending the code.
        if !attempt.state_matches(returned_state) {
            return Err(AuthError::LoginRejected);
        }

        let sign_in = match self.provider.exchange_code(code, attempt).await {
            Ok(sign_in) => sign_in,
            Err(IdentityError::Rejected(reason)) => {
                tracing::warn!(reason, "identity provider rejected a sign-in");
                return Err(AuthError::LoginRejected);
            }
            Err(IdentityError::Unavailable(cause)) => return Err(AuthError::Internal(cause)),
        };

        // An unverified address may not belong to the person signing in.
        let identity = sign_in.identity;

        if !identity.email_verified {
            return Err(AuthError::UnverifiedEmail);
        }

        let user = self.repository.upsert_google_user(&identity).await?;

        Ok((user, sign_in.mail_access))
    }

    /// Open a new session for `user`.
    async fn open_session(&self, user: UserId) -> Result<AppSession, AuthError> {
        let now = self.clock.now();
        let token = SessionToken::generate()?;
        let expires_at = now + SESSION_LIFETIME;

        self.repository
            .create_session(&token.hash(), user, expires_at)
            .await?;

        // Housekeeping: a failure here must not fail a sign-in that worked.
        if let Err(error) = self.repository.delete_expired_sessions(now).await {
            tracing::warn!(?error, "failed to delete expired sessions");
        }

        Ok(AppSession { token, expires_at })
    }
}

impl<P, R, C, L, A> AuthService for AuthServiceImpl<P, R, C, L, A>
where
    P: IdentityProvider,
    R: AuthRepository,
    C: Clock,
    L: SessionListener,
    A: AvatarProcessor,
{
    fn begin_login(&self) -> Result<LoginStart, AuthError> {
        let attempt = LoginAttempt::generate()?;
        let authorization_url = self.provider.authorization_url(&attempt);

        Ok(LoginStart {
            authorization_url,
            attempt,
        })
    }

    #[tracing::instrument(skip_all)]
    async fn complete_login(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> Result<SignedIn, AuthError> {
        let (user, mail_access) = self.verify_sign_in(attempt, returned_state, code).await?;
        let session = self.open_session(user.id).await?;

        // The sign-in is complete; let the rest of the app react to it.
        self.listener.signed_in(user.id, mail_access).await;

        Ok(SignedIn {
            user,
            session_token: session.token,
        })
    }

    fn begin_app_login(&self, challenge: AppChallenge) -> Result<LoginStart, AuthError> {
        let attempt = LoginAttempt::generate_for_app(challenge)?;
        let authorization_url = self.provider.authorization_url(&attempt);

        Ok(LoginStart {
            authorization_url,
            attempt,
        })
    }

    #[tracing::instrument(skip_all)]
    async fn complete_app_login(
        &self,
        attempt: &LoginAttempt,
        returned_state: &str,
        code: &str,
    ) -> Result<AppSignInCode, AuthError> {
        // Only an attempt the app started ends with a code for the app.
        let challenge = attempt
            .app_challenge()
            .ok_or(AuthError::LoginRejected)?
            .clone();

        let (user, mail_access) = self.verify_sign_in(attempt, returned_state, code).await?;

        let now = self.clock.now();
        let app_code = AppSignInCode::generate()?;

        self.repository
            .create_app_sign_in(
                &app_code.hash(),
                user.id,
                &challenge,
                now + APP_SIGN_IN_LIFETIME,
            )
            .await?;

        // Housekeeping: a failure here must not fail a sign-in that worked.
        if let Err(error) = self.repository.delete_expired_app_sign_ins(now).await {
            tracing::warn!(?error, "failed to delete expired app sign-ins");
        }

        // The person has signed in (the app's session follows in a moment):
        // the mailbox access they granted is theirs from now.
        self.listener.signed_in(user.id, mail_access).await;

        Ok(app_code)
    }

    #[tracing::instrument(skip_all)]
    async fn redeem_app_sign_in(
        &self,
        code: &AppSignInCode,
        verifier: &str,
    ) -> Result<AppSession, AuthError> {
        // Taken, not read: the code is spent whatever happens next, so it
        // can be tried only once.
        let pending = self
            .repository
            .take_app_sign_in(&code.hash())
            .await?
            .ok_or(AuthError::LoginRejected)?;

        if pending.expires_at <= self.clock.now() {
            return Err(AuthError::LoginRejected);
        }

        // Only the app that started the sign-in holds the verifier.
        if !pending.challenge.is_answered_by(verifier) {
            tracing::warn!("an app sign-in code was presented with the wrong verifier");
            return Err(AuthError::LoginRejected);
        }

        // An account deleted in the meantime took its code with it.
        self.open_session(pending.user).await
    }

    #[tracing::instrument(skip_all)]
    async fn authenticate(&self, token: &SessionToken) -> Result<User, AuthError> {
        self.repository
            .find_session_user(&token.hash(), self.clock.now())
            .await?
            .ok_or(AuthError::Unauthenticated)
    }

    #[tracing::instrument(skip_all)]
    async fn sign_out(&self, token: &SessionToken) -> Result<(), AuthError> {
        let token_hash = token.hash();

        // Find out whose session this is before it is gone, so the rest of
        // the app can be told. An unknown or expired token is no one's.
        let user = self
            .repository
            .find_session_user(&token_hash, self.clock.now())
            .await?;

        self.repository.delete_session(&token_hash).await?;

        if let Some(user) = user {
            self.listener.signed_out(user.id).await;
        }

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    async fn delete_account(&self, user: UserId) -> Result<DeletedAccount, AuthError> {
        // Let go of the mailbox first, so the import stops writing mail for
        // an account that is about to be gone, and withdraw Gyre's access
        // at Google while a key to do it with is still held. A refusal
        // there never stops the deletion.
        let google_access_revoked = self.listener.account_deleting(user).await;
        self.repository.delete_user(user).await?;

        tracing::info!(google_access_revoked, "deleted an account");
        Ok(DeletedAccount {
            google_access_revoked,
        })
    }

    // The name stays out of the span: it is personal data.
    #[tracing::instrument(skip(self, name))]
    async fn rename(&self, user: UserId, name: DisplayName) -> Result<User, AuthError> {
        self.repository
            .set_display_name(user, &name)
            .await?
            // The account is gone (deleted mid-request): as signed out.
            .ok_or(AuthError::Unauthenticated)
    }

    // The picture stays out of the span: it is personal data.
    #[tracing::instrument(skip(self, upload))]
    async fn set_avatar(&self, user: UserId, upload: Vec<u8>) -> Result<User, AuthError> {
        // Refuse a large upload before doing any work on it.
        if upload.len() > MAX_AVATAR_UPLOAD_BYTES {
            return Err(AuthError::InvalidAvatar(
                "the picture is too large; choose one under 200 KB",
            ));
        }

        let avatar = self.avatars.process(upload).await?;

        self.repository
            .set_avatar(user, &avatar, self.clock.now())
            .await?
            .ok_or(AuthError::Unauthenticated)
    }

    #[tracing::instrument(skip(self))]
    async fn avatar(&self, user: UserId) -> Result<Avatar, AuthError> {
        self.repository
            .avatar(user)
            .await?
            .ok_or(AuthError::NoAvatar)
    }

    #[tracing::instrument(skip(self))]
    async fn remove_avatar(&self, user: UserId) -> Result<User, AuthError> {
        self.repository
            .remove_avatar(user)
            .await?
            .ok_or(AuthError::Unauthenticated)
    }
}
