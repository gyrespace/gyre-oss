use std::sync::Arc;

use anyhow::Context;
use api_service::{api, config::Config, mailbox_session::MailboxFollowsSession};
use auth_core::service::AuthServiceImpl;
use auth_inbound::axum_router::AuthRouterState;
use auth_outbound::{
    avatars::ImageAvatarProcessor,
    google::{GoogleConfig, GoogleIdentityProvider},
    pg::PgAuthRepository,
};
use emails_core::{images::ImageLinks, service::EmailServiceImpl};
use emails_inbound::{axum_router::EmailsRouterState, sync::MailSync};
use emails_outbound::{
    gmail::GmailMailProvider, images::HttpImageFetcher, memory::InMemoryMailAccessStore,
    pg::PgEmailRepository,
};
use gyre_clock::SystemClock;
use gyre_crypto::{cipher::Cipher, mac::MacKey};
use notes_core::service::NoteServiceImpl;
use notes_inbound::axum_router::NotesRouterState;
use notes_outbound::pg::PgNoteRepository;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    gyre_entrypoint::init();

    let config = Config::from_env().context("failed to load configuration")?;

    let pool = gyre_db_client::connect(&config.database_url, config.database_max_connections)
        .await
        .context("failed to connect to the database")?;

    gyre_db_client::migrate(&pool)
        .await
        .context("failed to migrate the database")?;

    // Stored email content is encrypted with this before it reaches the
    // database. A missing or malformed key stops the service here, before it
    // can store anything unencrypted.
    // Its own cipher and key, so that key opens email and nothing else.
    let email_cipher = Cipher::from_base64(
        config.email_encryption_key.expose(),
        config
            .email_encryption_key_previous
            .as_ref()
            .map(|key| key.expose()),
    )
    .context("failed to set up email encryption")?;

    // Composition: each domain service gets its outbound adapters here, and
    // its inbound adapter gets the service.
    let emails = Arc::new(EmailServiceImpl::new(
        GmailMailProvider::new().context("failed to set up the Gmail client")?,
        PgEmailRepository::new(pool.clone(), email_cipher),
        // The keys to connected mailboxes live in this process's memory and
        // nowhere else.
        InMemoryMailAccessStore::new(),
        // Images in emails are fetched by this service, from public web
        // servers only, so a reader's browser never contacts a sender.
        HttpImageFetcher::new().context("failed to set up the image fetcher")?,
        // The service fetches only image addresses it signed. The key is
        // made here and lives as long as the process, like the mailbox keys
        // above: after a restart an open email is loaded again anyway.
        ImageLinks::new(MacKey::random().context("failed to make the image link key")?),
        SystemClock,
    ));
    // One driver for every mailbox's background import: sign-in starts it,
    // an open inbox keeps it checking for new mail.
    let mail_sync = MailSync::new(Arc::clone(&emails));

    let google = GoogleIdentityProvider::new(GoogleConfig::new(
        config.google_client_id.clone(),
        config.google_client_secret.expose().to_owned(),
        config.google_redirect_url(),
    ))
    .context("failed to set up Google sign-in")?;
    // Auth does not know about emails: it announces sign-ins and sign-outs,
    // and the listener connects that person's mailbox and starts its
    // import, or disconnects it.
    let auth = AuthServiceImpl::new(
        google,
        PgAuthRepository::new(pool.clone()),
        SystemClock,
        MailboxFollowsSession::new(Arc::clone(&emails), mail_sync.clone()),
        // Uploaded profile pictures are decoded within limits and
        // re-encoded before they are stored.
        ImageAvatarProcessor::new(),
    );

    let notes = NoteServiceImpl::new(PgNoteRepository::new(pool.clone()));

    let app = api::router(
        NotesRouterState::new(notes),
        EmailsRouterState::new(emails, mail_sync),
        AuthRouterState::new(auth),
    );

    tracing::info!(
        redirect_url = config.google_redirect_url(),
        "Google sign-in is configured; this redirect URI must be registered on the OAuth client"
    );

    api::serve(&config, app).await?;

    pool.close().await;
    Ok(())
}
