//! Connects a person's mailbox when they sign in and disconnects it when
//! they sign out.
//!
//! This is the glue between two domains that do not know each other: auth
//! announces sign-ins and sign-outs through its `SessionListener` port, and
//! this adapter turns them into calls on the emails service and its sync
//! driver.

use std::sync::Arc;

use auth_core::{models::MailGrant, ports::SessionListener};
use emails_core::{
    models::{MailAccess, MailAccessToken},
    ports::EmailService,
};
use emails_inbound::sync::MailSync;
use user_id::UserId;

#[cfg(test)]
mod test;

/// A [`SessionListener`] that keeps the emails service's mailbox connection
/// in step with the person's session, and starts importing their inbox
/// after each sign-in.
pub struct MailboxFollowsSession<E> {
    emails: Arc<E>,
    sync: MailSync<E>,
}

impl<E> MailboxFollowsSession<E> {
    /// Create a listener that drives `emails` and starts imports on `sync`.
    pub fn new(emails: Arc<E>, sync: MailSync<E>) -> Self {
        Self { emails, sync }
    }
}

impl<E: EmailService> SessionListener for MailboxFollowsSession<E> {
    async fn signed_in(&self, user: UserId, mail_access: Option<MailGrant>) {
        let Some(grant) = mail_access else {
            // Signed in, but without the mailbox permission: remember that,
            // so the home page can say why there is no mail.
            if let Err(error) = self.emails.record_access_not_granted(user).await {
                tracing::error!(?error, "could not record the missing mail access");
            }
            return;
        };

        let access = MailAccess {
            token: MailAccessToken::new(grant.token.expose()),
            expires_at: grant.expires_at,
        };

        // Connect and mark the import as running before the sign-in is
        // answered, so the first page load already shows it.
        if let Err(error) = self.emails.connect_mailbox(user, access).await {
            tracing::error!(?error, "could not connect the mailbox");
            return;
        }

        // The newest page lands within seconds; older mail follows in the
        // background. The sign-in does not wait for either.
        self.sync.start(user);
    }

    async fn signed_out(&self, user: UserId) {
        // Signing out anywhere drops the key: a signed-out person's mailbox
        // must not stay reachable through the server. A running import
        // stops at its next step.
        self.emails.disconnect_mailbox(user).await;
    }

    async fn account_deleting(&self, user: UserId) -> bool {
        // As on signing out, and the permission is withdrawn at Google too,
        // so signing up again asks for it afresh.
        self.emails.revoke_mailbox(user).await
    }
}
