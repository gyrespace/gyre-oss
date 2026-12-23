use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use chrono::{DateTime, TimeZone, Utc};
use user_id::UserId;
use uuid::Uuid;

use super::*;
use crate::models::{
    AccessToken, AppSignInCodeHash, GoogleIdentity, GoogleSignIn, MAX_AVATAR_UPLOAD_BYTES,
    MAX_DISPLAY_NAME_CHARS, MailGrant, PendingAppSignIn, SessionTokenHash,
};

fn lock<T>(mutex: &Mutex<T>) -> anyhow::Result<MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))
}

/// What the fake provider answers when a code is redeemed.
#[derive(Clone)]
enum ProviderAnswer {
    Identity(GoogleIdentity),
    Rejected,
    Unavailable,
}

#[derive(Clone)]
struct FakeProvider {
    answer: ProviderAnswer,
    /// The mailbox access handed out with an identity, if the person
    /// "granted" it.
    mail_access: Option<MailGrant>,
    exchanges: Arc<AtomicUsize>,
}

impl FakeProvider {
    fn answering(answer: ProviderAnswer) -> Self {
        Self {
            answer,
            mail_access: Some(mail_grant()),
            exchanges: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl IdentityProvider for FakeProvider {
    fn authorization_url(&self, attempt: &LoginAttempt) -> String {
        format!("https://provider.test/auth?state={}", attempt.state())
    }

    async fn exchange_code(
        &self,
        _code: &str,
        _attempt: &LoginAttempt,
    ) -> Result<GoogleSignIn, IdentityError> {
        self.exchanges.fetch_add(1, Ordering::SeqCst);

        match &self.answer {
            ProviderAnswer::Identity(identity) => Ok(GoogleSignIn {
                identity: identity.clone(),
                mail_access: self.mail_access.clone(),
            }),
            ProviderAnswer::Rejected => Err(IdentityError::Rejected("invalid_grant".to_owned())),
            ProviderAnswer::Unavailable => {
                Err(IdentityError::Unavailable(anyhow::anyhow!("timed out")))
            }
        }
    }
}

/// One stored session: whose it is and when it stops working.
#[derive(Clone, Copy)]
struct FakeSession {
    user: UserId,
    expires_at: DateTime<Utc>,
}

/// A stored picture and when it was set.
type StoredAvatar = (Avatar, DateTime<Utc>);

#[derive(Clone, Default)]
struct FakeRepository {
    users: Arc<Mutex<HashMap<String, User>>>,
    sessions: Arc<Mutex<HashMap<SessionTokenHash, FakeSession>>>,
    /// Names people chose, which win over Google's, as in the real table.
    chosen_names: Arc<Mutex<HashMap<UserId, String>>>,
    /// Profile pictures and when each was set.
    avatars: Arc<Mutex<HashMap<UserId, StoredAvatar>>>,
    /// Sign-ins finished for the desktop app, waiting for it.
    app_sign_ins: Arc<Mutex<HashMap<AppSignInCodeHash, PendingAppSignIn>>>,
}

impl FakeRepository {
    fn user(&self, id: UserId) -> anyhow::Result<Option<User>> {
        Ok(lock(&self.users)?
            .values()
            .find(|user| user.id == id)
            .cloned())
    }

    /// `user` as the app sees it: with the name they chose, if any.
    fn shown(&self, mut user: User) -> anyhow::Result<User> {
        if let Some(name) = lock(&self.chosen_names)?.get(&user.id) {
            user.name = name.clone();
        }
        user.avatar_updated_at = lock(&self.avatars)?.get(&user.id).map(|(_, at)| *at);
        Ok(user)
    }
}

impl AuthRepository for FakeRepository {
    async fn upsert_google_user(&self, identity: &GoogleIdentity) -> anyhow::Result<User> {
        let mut users = lock(&self.users)?;
        let id = users
            .get(&identity.subject)
            .map_or_else(|| UserId(Uuid::now_v7()), |user| user.id);
        let user = User {
            id,
            email: identity.email.clone(),
            name: identity.name.clone(),
            avatar_updated_at: None,
        };
        users.insert(identity.subject.clone(), user.clone());
        drop(users);
        self.shown(user)
    }

    async fn create_session(
        &self,
        token_hash: &SessionTokenHash,
        user: UserId,
        expires_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        lock(&self.sessions)?.insert(*token_hash, FakeSession { user, expires_at });
        Ok(())
    }

    async fn find_session_user(
        &self,
        token_hash: &SessionTokenHash,
        now: DateTime<Utc>,
    ) -> anyhow::Result<Option<User>> {
        let Some(session) = lock(&self.sessions)?.get(token_hash).copied() else {
            return Ok(None);
        };

        if session.expires_at <= now {
            return Ok(None);
        }

        let user = lock(&self.users)?
            .values()
            .find(|user| user.id == session.user)
            .cloned();
        user.map(|user| self.shown(user)).transpose()
    }

    async fn delete_session(&self, token_hash: &SessionTokenHash) -> anyhow::Result<()> {
        lock(&self.sessions)?.remove(token_hash);
        Ok(())
    }

    async fn set_display_name(
        &self,
        user: UserId,
        name: &DisplayName,
    ) -> anyhow::Result<Option<User>> {
        let found = lock(&self.users)?
            .values()
            .find(|candidate| candidate.id == user)
            .cloned();
        let Some(found) = found else {
            return Ok(None);
        };

        lock(&self.chosen_names)?.insert(user, name.as_str().to_owned());
        self.shown(found).map(Some)
    }

    async fn set_avatar(
        &self,
        user: UserId,
        avatar: &Avatar,
        at: DateTime<Utc>,
    ) -> anyhow::Result<Option<User>> {
        let Some(found) = self.user(user)? else {
            return Ok(None);
        };

        lock(&self.avatars)?.insert(user, (avatar.clone(), at));
        self.shown(found).map(Some)
    }

    async fn avatar(&self, user: UserId) -> anyhow::Result<Option<Avatar>> {
        Ok(lock(&self.avatars)?
            .get(&user)
            .map(|(avatar, _)| avatar.clone()))
    }

    async fn remove_avatar(&self, user: UserId) -> anyhow::Result<Option<User>> {
        let Some(found) = self.user(user)? else {
            return Ok(None);
        };

        lock(&self.avatars)?.remove(&user);
        self.shown(found).map(Some)
    }

    async fn delete_user(&self, user: UserId) -> anyhow::Result<()> {
        // As the database's ON DELETE CASCADE does: everything of theirs goes.
        lock(&self.users)?.retain(|_, candidate| candidate.id != user);
        lock(&self.sessions)?.retain(|_, session| session.user != user);
        lock(&self.chosen_names)?.remove(&user);
        lock(&self.avatars)?.remove(&user);
        lock(&self.app_sign_ins)?.retain(|_, pending| pending.user != user);
        Ok(())
    }

    async fn create_app_sign_in(
        &self,
        code_hash: &AppSignInCodeHash,
        user: UserId,
        challenge: &AppChallenge,
        expires_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        lock(&self.app_sign_ins)?.insert(
            *code_hash,
            PendingAppSignIn {
                user,
                challenge: challenge.clone(),
                expires_at,
            },
        );
        Ok(())
    }

    async fn take_app_sign_in(
        &self,
        code_hash: &AppSignInCodeHash,
    ) -> anyhow::Result<Option<PendingAppSignIn>> {
        Ok(lock(&self.app_sign_ins)?.remove(code_hash))
    }

    async fn delete_expired_app_sign_ins(&self, now: DateTime<Utc>) -> anyhow::Result<()> {
        lock(&self.app_sign_ins)?.retain(|_, pending| pending.expires_at > now);
        Ok(())
    }

    async fn delete_expired_sessions(&self, now: DateTime<Utc>) -> anyhow::Result<()> {
        lock(&self.sessions)?.retain(|_, session| session.expires_at > now);
        Ok(())
    }
}

/// The mailbox access the fake provider grants.
fn mail_grant() -> MailGrant {
    MailGrant {
        token: AccessToken::new("mail-access-token"),
        expires_at: Utc
            .timestamp_opt(1_800_003_600, 0)
            .single()
            .expect("valid timestamp"),
    }
}

/// One thing the listener was told.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SessionEvent {
    SignedIn {
        user: UserId,
        mail_access: Option<MailGrant>,
    },
    SignedOut {
        user: UserId,
    },
    AccountDeleting {
        user: UserId,
    },
}

/// Remembers everything it was told.
#[derive(Clone, Default)]
struct RecordingListener {
    events: Arc<Mutex<Vec<SessionEvent>>>,
    /// When set, the access at Google cannot be withdrawn.
    cannot_revoke: Arc<AtomicBool>,
}

impl SessionListener for RecordingListener {
    async fn signed_in(&self, user: UserId, mail_access: Option<MailGrant>) {
        if let Ok(mut events) = self.events.lock() {
            events.push(SessionEvent::SignedIn { user, mail_access });
        }
    }

    async fn signed_out(&self, user: UserId) {
        if let Ok(mut events) = self.events.lock() {
            events.push(SessionEvent::SignedOut { user });
        }
    }

    /// Withdraws the access unless told it cannot.
    async fn account_deleting(&self, user: UserId) -> bool {
        if let Ok(mut events) = self.events.lock() {
            events.push(SessionEvent::AccountDeleting { user });
        }
        !self.cannot_revoke.load(Ordering::SeqCst)
    }
}

/// Stands in for the image library: an upload that starts with `PNG` is a
/// picture, and its "processed" form says so; anything else is refused.
#[derive(Clone, Default)]
struct FakeAvatars {
    processed: Arc<AtomicUsize>,
}

impl AvatarProcessor for FakeAvatars {
    async fn process(&self, upload: Vec<u8>) -> Result<Avatar, AuthError> {
        self.processed.fetch_add(1, Ordering::SeqCst);

        if upload.starts_with(b"PNG") {
            let mut processed = b"processed:".to_vec();
            processed.extend_from_slice(&upload);
            Ok(Avatar::from_processed_png(processed))
        } else {
            Err(AuthError::InvalidAvatar("not a picture"))
        }
    }
}

/// A clock the test moves by hand.
#[derive(Clone)]
struct FakeClock(Arc<Mutex<DateTime<Utc>>>);

impl FakeClock {
    fn at_start() -> Self {
        Self(Arc::new(Mutex::new(
            Utc.timestamp_opt(1_800_000_000, 0)
                .single()
                .expect("valid timestamp"),
        )))
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().expect("clock lock") += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock lock")
    }
}

fn ada() -> GoogleIdentity {
    GoogleIdentity {
        subject: "google-subject-1".to_owned(),
        email: "ada@example.com".to_owned(),
        email_verified: true,
        name: "Ada Lovelace".to_owned(),
    }
}

struct Harness {
    service:
        AuthServiceImpl<FakeProvider, FakeRepository, FakeClock, RecordingListener, FakeAvatars>,
    avatars: FakeAvatars,
    provider: FakeProvider,
    repository: FakeRepository,
    clock: FakeClock,
    listener: RecordingListener,
}

fn harness(answer: ProviderAnswer) -> Harness {
    harness_with(FakeProvider::answering(answer))
}

fn harness_with(provider: FakeProvider) -> Harness {
    let repository = FakeRepository::default();
    let clock = FakeClock::at_start();
    let listener = RecordingListener::default();
    let avatars = FakeAvatars::default();

    Harness {
        service: AuthServiceImpl::new(
            provider.clone(),
            repository.clone(),
            clock.clone(),
            listener.clone(),
            avatars.clone(),
        ),
        avatars,
        provider,
        repository,
        clock,
        listener,
    }
}

impl Harness {
    /// Run a whole sign-in the way a browser would.
    async fn sign_in(&self) -> Result<SignedIn, AuthError> {
        let start = self.service.begin_login()?;
        let state = start.attempt.state().to_owned();
        self.service
            .complete_login(&start.attempt, &state, "code-from-google")
            .await
    }
}

/// A PKCE verifier and its challenge, as the desktop app makes them.
const APP_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

fn app_challenge() -> anyhow::Result<AppChallenge> {
    AppChallenge::parse("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        .ok_or_else(|| anyhow::anyhow!("the example challenge is well formed"))
}

impl Harness {
    /// Run a whole sign-in the way the desktop app's browser trip would.
    async fn sign_in_for_app(&self) -> Result<AppSignInCode, AuthError> {
        let start = self.service.begin_app_login(app_challenge()?)?;
        let state = start.attempt.state().to_owned();
        self.service
            .complete_app_login(&start.attempt, &state, "code-from-google")
            .await
    }
}

#[test]
fn login_attempts_survive_the_cookie_round_trip() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?;

    let restored = LoginAttempt::from_cookie_value(&attempt.to_cookie_value());

    assert_eq!(restored, Some(attempt));
    Ok(())
}

#[test]
fn malformed_login_cookies_are_refused() {
    assert_eq!(LoginAttempt::from_cookie_value(""), None);
    assert_eq!(LoginAttempt::from_cookie_value("state.verifier"), None);
    assert_eq!(LoginAttempt::from_cookie_value("state..nonce"), None);
    assert_eq!(LoginAttempt::from_cookie_value("a.b.c.d"), None);
}

#[test]
fn each_login_attempt_has_its_own_unguessable_secrets() -> anyhow::Result<()> {
    let first = LoginAttempt::generate()?;
    let second = LoginAttempt::generate()?;

    // 32 random bytes are 43 base64url characters.
    for secret in [first.state(), first.code_verifier(), first.nonce()] {
        assert_eq!(secret.len(), 43);
    }
    assert_ne!(first.state(), second.state());
    assert_ne!(first.state(), first.code_verifier());
    assert_ne!(first.code_verifier(), first.nonce());
    Ok(())
}

#[test]
fn session_tokens_are_never_printed() -> anyhow::Result<()> {
    let token = SessionToken::generate()?;

    assert_eq!(format!("{token:?}"), "SessionToken(<redacted>)");
    Ok(())
}

#[test]
fn begin_login_sends_the_browser_to_the_provider_with_the_attempts_state() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let start = harness.service.begin_login()?;

    assert_eq!(
        start.authorization_url,
        format!("https://provider.test/auth?state={}", start.attempt.state())
    );
    Ok(())
}

#[tokio::test]
async fn a_completed_login_opens_a_session_for_the_account() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let signed_in = harness.sign_in().await?;

    assert_eq!(signed_in.user.email, "ada@example.com");
    assert_eq!(signed_in.user.name, "Ada Lovelace");

    let expiries: Vec<_> = lock(&harness.repository.sessions)?
        .values()
        .map(|session| session.expires_at)
        .collect();
    assert_eq!(expiries, vec![harness.clock.now() + SESSION_LIFETIME]);

    let authenticated = harness
        .service
        .authenticate(&signed_in.session_token)
        .await?;
    assert_eq!(authenticated, signed_in.user);
    Ok(())
}

#[tokio::test]
async fn signing_in_again_reuses_the_account() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let first = harness.sign_in().await?;
    let second = harness.sign_in().await?;

    assert_eq!(first.user.id, second.user.id);
    assert_ne!(first.session_token, second.session_token);
    Ok(())
}

#[tokio::test]
async fn a_response_with_another_state_is_rejected_without_spending_the_code() -> anyhow::Result<()>
{
    let harness = harness(ProviderAnswer::Identity(ada()));
    let start = harness.service.begin_login()?;

    let result = harness
        .service
        .complete_login(&start.attempt, "state-from-another-browser", "code")
        .await;

    assert!(matches!(result, Err(AuthError::LoginRejected)));
    assert_eq!(harness.provider.exchanges.load(Ordering::SeqCst), 0);
    assert!(lock(&harness.repository.sessions)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn an_unverified_email_gets_no_account_and_no_session() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(GoogleIdentity {
        email_verified: false,
        ..ada()
    }));

    let result = harness.sign_in().await;

    assert!(matches!(result, Err(AuthError::UnverifiedEmail)));
    assert!(lock(&harness.repository.users)?.is_empty());
    assert!(lock(&harness.repository.sessions)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_code_the_provider_rejects_fails_the_login() {
    let harness = harness(ProviderAnswer::Rejected);

    let result = harness.sign_in().await;

    assert!(matches!(result, Err(AuthError::LoginRejected)));
}

#[tokio::test]
async fn an_unreachable_provider_is_an_internal_error() {
    let harness = harness(ProviderAnswer::Unavailable);

    let result = harness.sign_in().await;

    assert!(matches!(result, Err(AuthError::Internal(_))));
}

#[tokio::test]
async fn a_session_stops_working_when_it_expires() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let signed_in = harness.sign_in().await?;

    harness
        .clock
        .advance(SESSION_LIFETIME - Duration::seconds(1));
    assert!(
        harness
            .service
            .authenticate(&signed_in.session_token)
            .await
            .is_ok()
    );

    harness.clock.advance(Duration::seconds(1));
    let result = harness.service.authenticate(&signed_in.session_token).await;

    assert!(matches!(result, Err(AuthError::Unauthenticated)));
    Ok(())
}

#[tokio::test]
async fn signing_in_clears_out_expired_sessions() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    harness.sign_in().await?;

    harness.clock.advance(SESSION_LIFETIME);
    harness.sign_in().await?;

    assert_eq!(lock(&harness.repository.sessions)?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn signing_out_ends_only_that_session() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let laptop = harness.sign_in().await?;
    let phone = harness.sign_in().await?;

    harness.service.sign_out(&laptop.session_token).await?;

    let result = harness.service.authenticate(&laptop.session_token).await;
    assert!(matches!(result, Err(AuthError::Unauthenticated)));
    assert!(
        harness
            .service
            .authenticate(&phone.session_token)
            .await
            .is_ok()
    );
    Ok(())
}

#[tokio::test]
async fn an_unknown_token_is_unauthenticated() {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let result = harness
        .service
        .authenticate(&SessionToken::from_presented("made-up"))
        .await;

    assert!(matches!(result, Err(AuthError::Unauthenticated)));
}

#[test]
fn access_tokens_are_never_printed() {
    let token = AccessToken::new("ya29.secret");

    assert_eq!(format!("{token:?}"), "AccessToken(<redacted>)");
}

#[tokio::test]
async fn a_completed_login_hands_the_granted_mail_access_to_the_listener() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let signed_in = harness.sign_in().await?;

    assert_eq!(
        *lock(&harness.listener.events)?,
        vec![SessionEvent::SignedIn {
            user: signed_in.user.id,
            mail_access: Some(mail_grant()),
        }]
    );
    Ok(())
}

#[tokio::test]
async fn signing_in_without_granting_mail_access_still_works() -> anyhow::Result<()> {
    let harness = harness_with(FakeProvider {
        mail_access: None,
        ..FakeProvider::answering(ProviderAnswer::Identity(ada()))
    });

    let signed_in = harness.sign_in().await?;

    assert!(
        harness
            .service
            .authenticate(&signed_in.session_token)
            .await
            .is_ok()
    );
    assert_eq!(
        *lock(&harness.listener.events)?,
        vec![SessionEvent::SignedIn {
            user: signed_in.user.id,
            mail_access: None,
        }]
    );
    Ok(())
}

#[tokio::test]
async fn a_failed_login_tells_the_listener_nothing() -> anyhow::Result<()> {
    let rejected = harness(ProviderAnswer::Rejected);
    let _ = rejected.sign_in().await;
    assert!(lock(&rejected.listener.events)?.is_empty());

    let unverified = harness(ProviderAnswer::Identity(GoogleIdentity {
        email_verified: false,
        ..ada()
    }));
    let _ = unverified.sign_in().await;
    assert!(lock(&unverified.listener.events)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn signing_out_tells_the_listener_whose_session_ended() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let signed_in = harness.sign_in().await?;

    harness.service.sign_out(&signed_in.session_token).await?;

    assert_eq!(
        lock(&harness.listener.events)?.last(),
        Some(&SessionEvent::SignedOut {
            user: signed_in.user.id
        })
    );
    Ok(())
}

#[tokio::test]
async fn signing_out_with_an_unknown_token_tells_the_listener_nothing() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    harness
        .service
        .sign_out(&SessionToken::from_presented("made-up"))
        .await?;

    assert!(lock(&harness.listener.events)?.is_empty());
    Ok(())
}

// ---- Deleting the account -------------------------------------------------

#[tokio::test]
async fn deleting_the_account_ends_every_session_and_removes_what_was_stored() -> anyhow::Result<()>
{
    let harness = harness(ProviderAnswer::Identity(ada()));
    let laptop = harness.sign_in().await?;
    let phone = harness.sign_in().await?;
    let ada_id = laptop.user.id;
    harness
        .service
        .rename(ada_id, DisplayName::new("Countess Lovelace")?)
        .await?;

    let deleted = harness.service.delete_account(ada_id).await?;

    assert!(deleted.google_access_revoked);
    for session in [&laptop, &phone] {
        let result = harness.service.authenticate(&session.session_token).await;
        assert!(matches!(result, Err(AuthError::Unauthenticated)));
    }
    assert!(harness.repository.user(ada_id)?.is_none());
    assert!(lock(&harness.repository.chosen_names)?.is_empty());
    // The rest of the app was told, so the mailbox is let go and Google's
    // permission withdrawn.
    assert_eq!(
        lock(&harness.listener.events)?.last(),
        Some(&SessionEvent::AccountDeleting { user: ada_id })
    );
    Ok(())
}

#[tokio::test]
async fn an_account_is_deleted_even_when_google_access_cannot_be_withdrawn() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let signed_in = harness.sign_in().await?;
    harness.listener.cannot_revoke.store(true, Ordering::SeqCst);

    let deleted = harness.service.delete_account(signed_in.user.id).await?;

    assert!(!deleted.google_access_revoked);
    assert!(harness.repository.user(signed_in.user.id)?.is_none());
    Ok(())
}

#[tokio::test]
async fn signing_in_after_deleting_starts_a_new_empty_account() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let before = harness.sign_in().await?;
    harness
        .service
        .rename(before.user.id, DisplayName::new("Countess Lovelace")?)
        .await?;
    harness.service.delete_account(before.user.id).await?;

    let after = harness.sign_in().await?;

    assert_ne!(after.user.id, before.user.id);
    // Google's name again: the chosen one went with the old account.
    assert_eq!(after.user.name, "Ada Lovelace");
    Ok(())
}

#[tokio::test]
async fn deleting_an_account_that_is_gone_succeeds() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    harness
        .service
        .delete_account(UserId(Uuid::now_v7()))
        .await?;
    Ok(())
}

// ---- Display names ---------------------------------------------------------

#[test]
fn a_display_name_is_kept_trimmed() -> anyhow::Result<()> {
    assert_eq!(DisplayName::new("  Ada King  ")?.as_str(), "Ada King");
    assert_eq!(
        DisplayName::new("Ada Lovelace-Byron")?.as_str(),
        "Ada Lovelace-Byron"
    );
    assert_eq!(DisplayName::new("Ådá 李")?.as_str(), "Ådá 李");
    Ok(())
}

#[test]
fn a_display_name_must_be_one_short_line_of_visible_text() {
    let longest = "a".repeat(MAX_DISPLAY_NAME_CHARS);
    let too_long = "a".repeat(MAX_DISPLAY_NAME_CHARS + 1);

    assert!(DisplayName::new(&longest).is_ok());

    for raw in [
        "",
        "   ",
        too_long.as_str(),
        "Ada\nLovelace",
        "Ada\rLovelace",
        "Ada\u{0}",
        "Ada\u{7}",
        // Text-direction overrides that make a name read as something else.
        "Ada\u{202E}ecalevoL",
        "Ada\u{2066}x",
        // Invisible characters.
        "Ada\u{200B}",
        "\u{FEFF}Ada",
    ] {
        assert!(
            matches!(DisplayName::new(raw), Err(AuthError::InvalidDisplayName(_))),
            "{raw:?} was accepted"
        );
    }
}

#[test]
fn length_counts_characters_not_bytes() {
    // 100 characters of three bytes each.
    assert!(DisplayName::new(&"李".repeat(MAX_DISPLAY_NAME_CHARS)).is_ok());
}

#[tokio::test]
async fn a_renamed_user_is_shown_by_the_new_name() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let signed_in = harness.sign_in().await?;

    let renamed = harness
        .service
        .rename(signed_in.user.id, DisplayName::new("Countess Lovelace")?)
        .await?;

    assert_eq!(renamed.name, "Countess Lovelace");
    assert_eq!(renamed.email, "ada@example.com");
    assert_eq!(renamed.id, signed_in.user.id);

    let authenticated = harness
        .service
        .authenticate(&signed_in.session_token)
        .await?;
    assert_eq!(authenticated.name, "Countess Lovelace");
    Ok(())
}

#[tokio::test]
async fn signing_in_again_keeps_the_chosen_name() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let first = harness.sign_in().await?;
    harness
        .service
        .rename(first.user.id, DisplayName::new("Countess Lovelace")?)
        .await?;

    // Google still says "Ada Lovelace".
    let second = harness.sign_in().await?;

    assert_eq!(second.user.name, "Countess Lovelace");
    Ok(())
}

#[tokio::test]
async fn renaming_an_account_that_is_gone_is_as_if_signed_out() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let result = harness
        .service
        .rename(UserId(Uuid::now_v7()), DisplayName::new("Nobody")?)
        .await;

    assert!(matches!(result, Err(AuthError::Unauthenticated)));
    Ok(())
}

// ---- Profile pictures --------------------------------------------------------

#[tokio::test]
async fn a_picture_is_processed_stored_and_dated() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let signed_in = harness.sign_in().await?;
    assert_eq!(signed_in.user.avatar_updated_at, None);

    let user = harness
        .service
        .set_avatar(signed_in.user.id, b"PNG pixels".to_vec())
        .await?;

    assert_eq!(user.avatar_updated_at, Some(harness.clock.now()));
    // What is stored is the processed picture, not the upload.
    let stored = harness.service.avatar(signed_in.user.id).await?;
    assert_eq!(stored.png(), b"processed:PNG pixels");

    // A session sees it too.
    let authenticated = harness
        .service
        .authenticate(&signed_in.session_token)
        .await?;
    assert_eq!(authenticated.avatar_updated_at, Some(harness.clock.now()));
    Ok(())
}

#[tokio::test]
async fn a_new_picture_replaces_the_old_one_with_a_new_date() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let id = harness.sign_in().await?.user.id;

    let first = harness.service.set_avatar(id, b"PNG one".to_vec()).await?;
    harness.clock.advance(Duration::minutes(1));
    let second = harness.service.set_avatar(id, b"PNG two".to_vec()).await?;

    assert_ne!(first.avatar_updated_at, second.avatar_updated_at);
    assert_eq!(
        harness.service.avatar(id).await?.png(),
        b"processed:PNG two"
    );
    Ok(())
}

#[tokio::test]
async fn an_upload_that_is_not_a_picture_changes_nothing() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let id = harness.sign_in().await?.user.id;

    let result = harness
        .service
        .set_avatar(id, b"<svg onload=alert(1)>".to_vec())
        .await;

    assert!(matches!(result, Err(AuthError::InvalidAvatar(_))));
    assert!(matches!(
        harness.service.avatar(id).await,
        Err(AuthError::NoAvatar)
    ));
    Ok(())
}

#[tokio::test]
async fn an_oversized_upload_is_refused_before_it_is_processed() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let id = harness.sign_in().await?.user.id;
    let mut upload = b"PNG".to_vec();
    upload.resize(MAX_AVATAR_UPLOAD_BYTES + 1, 0);

    let result = harness.service.set_avatar(id, upload).await;

    assert!(matches!(result, Err(AuthError::InvalidAvatar(_))));
    assert_eq!(harness.avatars.processed.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn removing_the_picture_goes_back_to_none() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let id = harness.sign_in().await?.user.id;
    harness
        .service
        .set_avatar(id, b"PNG pixels".to_vec())
        .await?;

    let user = harness.service.remove_avatar(id).await?;

    assert_eq!(user.avatar_updated_at, None);
    assert!(matches!(
        harness.service.avatar(id).await,
        Err(AuthError::NoAvatar)
    ));
    // Removing again is fine.
    harness.service.remove_avatar(id).await?;
    Ok(())
}

#[tokio::test]
async fn a_picture_for_an_account_that_is_gone_is_as_if_signed_out() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let nobody = UserId(Uuid::now_v7());

    let result = harness.service.set_avatar(nobody, b"PNG".to_vec()).await;

    assert!(matches!(result, Err(AuthError::Unauthenticated)));
    Ok(())
}

// ---- The desktop app's sign-in ------------------------------------------

#[test]
fn an_app_attempt_keeps_its_challenge_through_the_cookie() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate_for_app(app_challenge()?)?;

    let restored = LoginAttempt::from_cookie_value(&attempt.to_cookie_value())
        .ok_or_else(|| anyhow::anyhow!("the cookie was refused"))?;

    assert_eq!(restored, attempt);
    assert_eq!(restored.app_challenge(), Some(&app_challenge()?));
    Ok(())
}

#[test]
fn a_login_cookie_with_a_malformed_challenge_is_refused() -> anyhow::Result<()> {
    let attempt = LoginAttempt::generate()?.to_cookie_value();

    assert!(LoginAttempt::from_cookie_value(&format!("{attempt}.short")).is_none());
    assert!(LoginAttempt::from_cookie_value(&format!("{attempt}.{}", "*".repeat(43))).is_none());
    assert!(
        LoginAttempt::from_cookie_value(&format!("{attempt}.{}.extra", app_challenge()?.as_str()))
            .is_none()
    );
    Ok(())
}

#[test]
fn challenges_and_codes_must_have_the_right_shape() {
    assert!(AppChallenge::parse("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").is_some());
    assert!(AppChallenge::parse("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c").is_none());
    assert!(AppChallenge::parse("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw+cM").is_none());
    assert!(AppSignInCode::from_presented("").is_none());
    assert!(AppSignInCode::from_presented(&"a".repeat(44)).is_none());
}

#[test]
fn only_the_right_verifier_answers_a_challenge() -> anyhow::Result<()> {
    let challenge = app_challenge()?;

    assert!(challenge.is_answered_by(APP_VERIFIER));
    assert!(!challenge.is_answered_by("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl"));
    // Too short, or not base64url, is no verifier at all.
    assert!(!challenge.is_answered_by("short"));
    assert!(!challenge.is_answered_by(&"a".repeat(129)));
    Ok(())
}

#[test]
fn app_secrets_are_never_printed() -> anyhow::Result<()> {
    let code = AppSignInCode::generate()?;
    let challenge = app_challenge()?;

    assert!(!format!("{code:?}").contains(code.as_str()));
    assert!(!format!("{challenge:?}").contains(challenge.as_str()));
    Ok(())
}

#[tokio::test]
async fn an_app_sign_in_opens_a_session_only_when_the_app_redeems_its_code() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let code = harness.sign_in_for_app().await?;

    // The browser got no session: only a code waits for the app.
    assert!(lock(&harness.repository.sessions)?.is_empty());

    let session = harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await?;
    let user = harness.service.authenticate(&session.token).await?;

    assert_eq!(user.email, "ada@example.com");
    assert_eq!(session.expires_at, harness.clock.now() + SESSION_LIFETIME);
    Ok(())
}

#[tokio::test]
async fn an_app_sign_in_hands_the_granted_mail_access_to_the_listener() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let code = harness.sign_in_for_app().await?;
    let session = harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await?;
    let user = harness.service.authenticate(&session.token).await?;

    assert_eq!(
        *lock(&harness.listener.events)?,
        vec![SessionEvent::SignedIn {
            user: user.id,
            mail_access: Some(mail_grant()),
        }]
    );
    Ok(())
}

#[tokio::test]
async fn an_app_code_works_only_once() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let code = harness.sign_in_for_app().await?;

    harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await?;
    let again = harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await;

    assert!(matches!(again, Err(AuthError::LoginRejected)));
    assert_eq!(lock(&harness.repository.sessions)?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn an_app_code_with_the_wrong_verifier_is_refused_and_spent() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let code = harness.sign_in_for_app().await?;

    let stolen = harness
        .service
        .redeem_app_sign_in(&code, "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl")
        .await;
    // Whoever has the right verifier is now too late: one try per code.
    let afterwards = harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await;

    assert!(matches!(stolen, Err(AuthError::LoginRejected)));
    assert!(matches!(afterwards, Err(AuthError::LoginRejected)));
    assert!(lock(&harness.repository.sessions)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn an_app_code_expires() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let code = harness.sign_in_for_app().await?;

    harness.clock.advance(APP_SIGN_IN_LIFETIME);
    let late = harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await;

    assert!(matches!(late, Err(AuthError::LoginRejected)));
    assert!(lock(&harness.repository.sessions)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn an_unknown_app_code_is_refused() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));

    let made_up = AppSignInCode::generate()?;
    let answer = harness
        .service
        .redeem_app_sign_in(&made_up, APP_VERIFIER)
        .await;

    assert!(matches!(answer, Err(AuthError::LoginRejected)));
    Ok(())
}

#[tokio::test]
async fn a_browser_attempt_cannot_end_with_an_app_code() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let start = harness.service.begin_login()?;
    let state = start.attempt.state().to_owned();

    let answer = harness
        .service
        .complete_app_login(&start.attempt, &state, "code-from-google")
        .await;

    assert!(matches!(answer, Err(AuthError::LoginRejected)));
    // Refused before Google's code was spent.
    assert_eq!(harness.provider.exchanges.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn an_app_sign_in_runs_the_same_checks_as_the_browsers() -> anyhow::Result<()> {
    let unverified = harness(ProviderAnswer::Identity(GoogleIdentity {
        email_verified: false,
        ..ada()
    }));
    let rejected = harness(ProviderAnswer::Rejected);

    assert!(matches!(
        unverified.sign_in_for_app().await,
        Err(AuthError::UnverifiedEmail)
    ));
    assert!(matches!(
        rejected.sign_in_for_app().await,
        Err(AuthError::LoginRejected)
    ));
    assert!(lock(&unverified.repository.app_sign_ins)?.is_empty());

    // Another state is refused before the code is spent.
    let other = harness(ProviderAnswer::Identity(ada()));
    let start = other.service.begin_app_login(app_challenge()?)?;
    let answer = other
        .service
        .complete_app_login(&start.attempt, "another-state", "code-from-google")
        .await;
    assert!(matches!(answer, Err(AuthError::LoginRejected)));
    assert_eq!(other.provider.exchanges.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn deleting_the_account_takes_its_waiting_app_codes() -> anyhow::Result<()> {
    let harness = harness(ProviderAnswer::Identity(ada()));
    let code = harness.sign_in_for_app().await?;
    let user = lock(&harness.repository.app_sign_ins)?
        .values()
        .next()
        .map(|pending| pending.user)
        .ok_or_else(|| anyhow::anyhow!("no app sign-in waiting"))?;

    harness.service.delete_account(user).await?;
    let answer = harness
        .service
        .redeem_app_sign_in(&code, APP_VERIFIER)
        .await;

    assert!(matches!(answer, Err(AuthError::LoginRejected)));
    Ok(())
}
