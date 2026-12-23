//! Sign-in, sign-out and the mailbox working together against a real
//! Postgres, with only Google and Gmail faked.

use std::{sync::Mutex, time::Duration};

use auth_core::{
    models::{
        AccessToken, GoogleIdentity, GoogleSignIn, IdentityError, LoginAttempt, SessionToken,
    },
    ports::{AuthService, IdentityProvider},
    service::AuthServiceImpl,
};
use auth_outbound::{avatars::ImageAvatarProcessor, pg::PgAuthRepository};
use chrono::{TimeZone, Utc};
use emails_core::{
    images::ImageLinks,
    models::{
        EmailError, FetchedEmail, Folder, ImportStatus, Inbox, MailError, MailboxChanges,
        MailboxPage, MailboxPosition, Mark, MessageContent, MessageLookup, MessagePart,
        OutgoingEmail, Sender, ThreadHeaders, UserLabel,
    },
    ports::MailProvider,
    service::{DEFAULT_LISTED_EMAILS, EmailServiceImpl},
};
use emails_outbound::{
    images::HttpImageFetcher, memory::InMemoryMailAccessStore, pg::PgEmailRepository,
};
use gyre_clock::SystemClock;
use gyre_crypto::{cipher::Cipher, mac::MacKey};
use sqlx::PgPool;

use super::*;

/// A Google that signs Ada in, with or without mailbox access.
struct FakeGoogle {
    grants_mail_access: bool,
}

impl IdentityProvider for FakeGoogle {
    fn authorization_url(&self, _attempt: &LoginAttempt) -> String {
        "https://provider.test/auth".to_owned()
    }

    async fn exchange_code(
        &self,
        _code: &str,
        _attempt: &LoginAttempt,
    ) -> Result<GoogleSignIn, IdentityError> {
        Ok(GoogleSignIn {
            identity: GoogleIdentity {
                subject: "google-subject-1".to_owned(),
                email: "ada@example.com".to_owned(),
                email_verified: true,
                name: "Ada Lovelace".to_owned(),
            },
            mail_access: self.grants_mail_access.then(|| MailGrant {
                token: AccessToken::new("ya29.mail-access"),
                expires_at: Utc::now() + chrono::Duration::hours(1),
            }),
        })
    }
}

/// A Gmail with one message, usable only with the token Google issued. It
/// remembers what was sent through it.
#[derive(Clone, Default)]
struct FakeGmail {
    sent: Arc<Mutex<Vec<OutgoingEmail>>>,
    /// Every token whose permission was withdrawn.
    revoked: Arc<Mutex<Vec<String>>>,
}

impl FakeGmail {
    fn check(access: &MailAccessToken) -> Result<(), MailError> {
        if access.expose() == "ya29.mail-access" {
            Ok(())
        } else {
            Err(MailError::AccessRejected)
        }
    }
}

/// The one message in the fake inbox.
fn welcome() -> Result<FetchedEmail, MailError> {
    let received_at = Utc
        .timestamp_opt(1_800_000_000, 0)
        .single()
        .ok_or_else(|| MailError::Unavailable(anyhow::anyhow!("invalid timestamp")))?;

    Ok(FetchedEmail {
        provider_id: "m1".to_owned(),
        thread_id: "t1".to_owned(),
        sender: Sender {
            name: "Grace Hopper".to_owned(),
            address: "grace@example.com".to_owned(),
        },
        subject: "Welcome".to_owned(),
        snippet: "Glad you joined".to_owned(),
        received_at,
        unread: true,
        recipients: "ada@example.com".to_owned(),
        labels: vec!["INBOX".to_owned(), "UNREAD".to_owned()],
    })
}

impl MailProvider for FakeGmail {
    async fn mailbox_position(
        &self,
        access: &MailAccessToken,
    ) -> Result<MailboxPosition, MailError> {
        FakeGmail::check(access)?;

        Ok(MailboxPosition {
            history_id: "100".to_owned(),
            inbox_total: Some(1),
        })
    }

    async fn mailbox_page(
        &self,
        access: &MailAccessToken,
        _page_token: Option<&str>,
        _size: u32,
    ) -> Result<MailboxPage, MailError> {
        FakeGmail::check(access)?;

        Ok(MailboxPage {
            ids: vec!["m1".to_owned()],
            next_page_token: None,
        })
    }

    async fn changes_since(
        &self,
        access: &MailAccessToken,
        history_id: &str,
    ) -> Result<MailboxChanges, MailError> {
        FakeGmail::check(access)?;

        Ok(MailboxChanges {
            message_ids: vec![],
            history_id: history_id.to_owned(),
        })
    }

    async fn mailbox_messages(
        &self,
        access: &MailAccessToken,
        ids: &[String],
    ) -> Result<MessageLookup, MailError> {
        FakeGmail::check(access)?;

        let welcome = welcome()?;
        let mut lookup = MessageLookup::default();
        for id in ids {
            if *id == welcome.provider_id {
                lookup.found.push(welcome.clone());
            } else {
                lookup.absent.push(id.clone());
            }
        }
        Ok(lookup)
    }

    async fn labels(&self, access: &MailAccessToken) -> Result<Vec<UserLabel>, MailError> {
        FakeGmail::check(access)?;
        Ok(vec![])
    }

    async fn message_content(
        &self,
        access: &MailAccessToken,
        provider_id: &str,
    ) -> Result<MessageContent, MailError> {
        FakeGmail::check(access)?;

        Ok(MessageContent {
            to: "ada@example.com".to_owned(),
            text: format!("The whole text of {provider_id}."),
            html: Some(format!(
                "<p>The whole <b>HTML</b> of {provider_id}.</p><script>alert(1)</script>\
                 <img src=\"http://169.254.169.254/latest/meta-data/\" alt=\"\">"
            )),
            thread: ThreadHeaders::default(),
        })
    }

    async fn message_parts(
        &self,
        access: &MailAccessToken,
        _provider_id: &str,
        _max_bytes: usize,
        _inline_only: bool,
    ) -> Result<Vec<MessagePart>, MailError> {
        FakeGmail::check(access)?;
        Ok(vec![])
    }

    async fn set_mark(
        &self,
        _access: &MailAccessToken,
        _provider_ids: &[String],
        _mark: Mark,
        _on: bool,
    ) -> Result<(), MailError> {
        Ok(())
    }

    async fn send(&self, access: &MailAccessToken, email: &OutgoingEmail) -> Result<(), MailError> {
        FakeGmail::check(access)?;

        self.sent
            .lock()
            .map_err(|_| MailError::Unavailable(anyhow::anyhow!("test lock poisoned")))?
            .push(email.clone());
        Ok(())
    }

    async fn revoke(&self, access: &MailAccessToken) -> Result<(), MailError> {
        FakeGmail::check(access)?;

        self.revoked
            .lock()
            .map_err(|_| MailError::Unavailable(anyhow::anyhow!("test lock poisoned")))?
            .push(access.expose().to_owned());
        Ok(())
    }
}

type Emails = EmailServiceImpl<
    FakeGmail,
    PgEmailRepository,
    InMemoryMailAccessStore,
    HttpImageFetcher,
    SystemClock,
>;
type Auth = AuthServiceImpl<
    FakeGoogle,
    PgAuthRepository,
    SystemClock,
    MailboxFollowsSession<Emails>,
    ImageAvatarProcessor,
>;

/// The real services over `pool`, with Google and Gmail faked.
struct App {
    auth: Auth,
    emails: Arc<Emails>,
    gmail: FakeGmail,
}

fn app(pool: PgPool, grants_mail_access: bool) -> anyhow::Result<App> {
    let gmail = FakeGmail::default();
    let cipher = Cipher::from_base64("QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=", None)?;
    let emails = Arc::new(EmailServiceImpl::new(
        gmail.clone(),
        PgEmailRepository::new(pool.clone(), cipher),
        InMemoryMailAccessStore::new(),
        // The real fetcher, with its production rules.
        HttpImageFetcher::new()?,
        ImageLinks::new(MacKey::random()?),
        SystemClock,
    ));
    let sync = MailSync::new(Arc::clone(&emails));
    let auth = AuthServiceImpl::new(
        FakeGoogle { grants_mail_access },
        PgAuthRepository::new(pool),
        SystemClock,
        MailboxFollowsSession::new(Arc::clone(&emails), sync),
        ImageAvatarProcessor::new(),
    );

    Ok(App {
        auth,
        emails,
        gmail,
    })
}

impl App {
    /// Sign Ada in and return her id and session token.
    async fn sign_in(&self) -> anyhow::Result<(UserId, SessionToken)> {
        let start = self.auth.begin_login()?;
        let state = start.attempt.state().to_owned();
        let signed_in = self
            .auth
            .complete_login(&start.attempt, &state, "code")
            .await?;

        Ok((signed_in.user.id, signed_in.session_token))
    }

    /// Wait for the background import to stop running.
    async fn settled_inbox(&self, owner: UserId) -> anyhow::Result<Inbox> {
        for _ in 0..500 {
            let inbox = self
                .emails
                .inbox(owner, Folder::Inbox, DEFAULT_LISTED_EMAILS)
                .await?;

            if !matches!(inbox.import, ImportStatus::Running { .. }) {
                return Ok(inbox);
            }

            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        anyhow::bail!("the import was still running after five seconds")
    }
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn signing_in_with_mail_access_connects_the_mailbox_and_imports_the_inbox(
    pool: PgPool,
) -> anyhow::Result<()> {
    let app = app(pool, true)?;

    let (ada, _session) = app.sign_in().await?;

    // The sign-in has returned: the import is running or already done, never
    // "not started".
    assert_ne!(
        app.emails
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .import,
        ImportStatus::NeverRun
    );

    let inbox = app.settled_inbox(ada).await?;

    assert!(inbox.mailbox_connected);
    assert!(matches!(
        inbox.import,
        ImportStatus::Completed { stored: 1, .. }
    ));
    assert_eq!(inbox.conversations.len(), 1);
    assert_eq!(inbox.conversations[0].latest.subject, "Welcome");
    assert_eq!(inbox.conversations[0].latest.sender.name, "Grace Hopper");
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_signed_in_person_can_open_an_imported_email_and_send_one(
    pool: PgPool,
) -> anyhow::Result<()> {
    let app = app(pool, true)?;
    let (ada, _session) = app.sign_in().await?;
    let inbox = app.settled_inbox(ada).await?;

    let opened = app
        .emails
        .open_email(ada, inbox.conversations[0].latest.id)
        .await?;

    assert_eq!(opened.email.subject, "Welcome");
    assert_eq!(opened.body, "The whole text of m1.");
    assert!(opened.has_html);

    let html = app
        .emails
        .email_html(ada, inbox.conversations[0].latest.id)
        .await?;
    assert!(
        html.as_str()
            .starts_with("<p>The whole <b>HTML</b> of m1.</p>"),
        "{}",
        html.as_str()
    );
    assert!(!html.as_str().contains("script"));
    // The image points at this service, not at where the email said.
    assert!(!html.as_str().contains("169.254"));
    assert!(html.as_str().contains(r#"<img src="image?u="#));

    let reply = OutgoingEmail::new("grace@example.com", "Thanks", "Happy to be here.")?;
    app.emails.send_email(ada, reply.clone()).await?;

    let sent = app
        .gmail
        .sent
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(*sent, [reply]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn an_email_cannot_make_the_service_fetch_from_inside_its_own_network(
    pool: PgPool,
) -> anyhow::Result<()> {
    // The fake mailbox's email carries an "image" at the address where
    // cloud providers serve machine credentials. The reference to it is
    // genuine, signed by this service; the real fetcher must still refuse.
    let app = app(pool, true)?;
    let (ada, _session) = app.sign_in().await?;
    let inbox = app.settled_inbox(ada).await?;
    let id = inbox.conversations[0].latest.id;

    let html = app.emails.email_html(ada, id).await?;
    let (encoded_url, signature) = html
        .as_str()
        .split_once(r#"<img src="image?u="#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .and_then(|(reference, _)| reference.split_once("&amp;s="))
        .ok_or_else(|| anyhow::anyhow!("no image reference in {}", html.as_str()))?;

    let result = app
        .emails
        .email_image(ada, id, encoded_url, signature)
        .await;

    assert!(
        matches!(result, Err(EmailError::ImageUnavailable)),
        "{result:?}"
    );
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn signing_out_disconnects_the_mailbox(pool: PgPool) -> anyhow::Result<()> {
    let app = app(pool, true)?;
    let (ada, session) = app.sign_in().await?;
    let inbox = app.settled_inbox(ada).await?;

    app.auth.sign_out(&session).await?;

    // The imported mail stays, but nothing can reach Gmail any more.
    let after = app
        .emails
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(!after.mailbox_connected);
    assert_eq!(after.conversations.len(), 1);

    let message = OutgoingEmail::new("grace@example.com", "Hi", "Hello")?;
    assert!(matches!(
        app.emails.send_email(ada, message).await,
        Err(EmailError::MailboxNotConnected)
    ));
    assert!(matches!(
        app.emails
            .open_email(ada, inbox.conversations[0].latest.id)
            .await,
        Err(EmailError::MailboxNotConnected)
    ));
    assert!(
        app.gmail
            .sent
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn deleting_the_account_withdraws_google_access_and_deletes_the_mail(
    pool: PgPool,
) -> anyhow::Result<()> {
    let app = app(pool, true)?;
    let (ada, _session) = app.sign_in().await?;
    app.settled_inbox(ada).await?;

    let deleted = app.auth.delete_account(ada).await?;

    assert!(deleted.google_access_revoked);
    assert_eq!(
        *app.gmail
            .revoked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        ["ya29.mail-access"]
    );
    // Nothing of the account is left to read, and no key to read Gmail with.
    let after = app
        .emails
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(!after.mailbox_connected);
    assert!(after.conversations.is_empty());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn deleting_after_the_access_is_gone_still_deletes_and_says_so(
    pool: PgPool,
) -> anyhow::Result<()> {
    let app = app(pool, true)?;
    let (ada, session) = app.sign_in().await?;
    app.settled_inbox(ada).await?;
    // Signing out (or an hour, or a restart) lets go of the key.
    app.auth.sign_out(&session).await?;

    let deleted = app.auth.delete_account(ada).await?;

    assert!(!deleted.google_access_revoked);
    assert!(
        app.gmail
            .revoked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn signing_in_without_mail_access_imports_nothing_and_says_why(
    pool: PgPool,
) -> anyhow::Result<()> {
    let app = app(pool, false)?;

    let (ada, _session) = app.sign_in().await?;

    let inbox = app
        .emails
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert_eq!(inbox.import, ImportStatus::AccessNotGranted);
    assert!(!inbox.mailbox_connected);
    assert!(inbox.conversations.is_empty());
    Ok(())
}
