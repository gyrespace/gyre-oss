//! The email service implementation.

use std::{collections::HashMap, sync::Mutex};

use chrono::{DateTime, Duration, Utc};
use gyre_clock::Clock;
use user_id::UserId;

use crate::html::SafeHtml;
use crate::images::{Image, ImageError, ImageLinks, ImageType};
use crate::models::{
    Backfill, CarriedOriginal, Conversation, Email, EmailError, EmailId, Folder, FolderSummary,
    ImportStatus, Inbox, LabelSummary, MAX_FORWARDED_BYTES, MAX_MARKED, MailAccess,
    MailAccessToken, MailError, MailboxAccess, Mark, MessageContent, MessageLookup, NewMail,
    OpenedEmail, OriginalStyle, OutgoingEmail, ReplyThread, StoredEmail, StoredImportStatus,
    is_user_label_id, shown_in_conversation,
};
use crate::ports::{EmailRepository, EmailService, ImageFetcher, MailAccessStore, MailProvider};

#[cfg(test)]
mod test;

/// How many emails the inbox lists when the caller does not say.
pub const DEFAULT_LISTED_EMAILS: u32 = 100;

/// The most emails one inbox request may list.
pub const MAX_LISTED_EMAILS: u32 = 1000;

/// How many messages one step of copying older mail takes. Small enough
/// that the first page, the newest mail, is stored within seconds of
/// sign-in; large enough that a mailbox of tens of thousands of messages is
/// copied within the hour its key lasts.
pub const OLDER_MAIL_PAGE_SIZE: u32 = 100;

/// How long an import may make no progress before it is shown as paused.
/// One that stops moving was cut off (the key expired or the process
/// stopped) and will not move again until the person signs in.
pub const IMPORT_STALE_AFTER: Duration = Duration::minutes(5);

/// How often the names of the person's labels are read again while their
/// mail is being checked: a label made or renamed in Gmail shows within
/// this long, even if no mail moves.
pub const LABELS_REFRESH_EVERY: Duration = Duration::minutes(10);

/// Refuse more emails than one request may mark at once.
fn check_marked(ids: &[EmailId]) -> Result<(), EmailError> {
    if ids.len() > MAX_MARKED {
        return Err(EmailError::TooManyMarked);
    }
    Ok(())
}

/// The email service, generic over its dependencies so tests can swap in
/// fakes.
pub struct EmailServiceImpl<P, R, S, I, C> {
    provider: P,
    repository: R,
    access: S,
    images: I,
    image_links: ImageLinks,
    clock: C,
    /// When each owner's label names were last read, in this process. Kept
    /// in memory: after a restart they are read again at the first check.
    labels_read_at: Mutex<HashMap<UserId, DateTime<Utc>>>,
}

impl<P, R, S, I, C> EmailServiceImpl<P, R, S, I, C> {
    /// Create a service that reaches mailboxes through `provider`, stores
    /// emails in `repository`, keeps mailbox keys in `access`, and fetches
    /// the images emails refer to through `images`, for the references
    /// `image_links` signs.
    pub fn new(
        provider: P,
        repository: R,
        access: S,
        images: I,
        image_links: ImageLinks,
        clock: C,
    ) -> Self {
        Self {
            provider,
            repository,
            access,
            images,
            image_links,
            clock,
            labels_read_at: Mutex::new(HashMap::new()),
        }
    }
}

/// What a failed provider call during an import means.
enum ImportFailure {
    /// The key no longer works; it has been dropped.
    Disconnected,
    /// Something else failed. Trying again later may work.
    Error(EmailError),
}

impl<P, R, S, I, C> EmailServiceImpl<P, R, S, I, C>
where
    R: EmailRepository,
    S: MailAccessStore,
    C: Clock,
{
    /// An [`Inbox`]: the import's state, then the emails `list` reads with
    /// one more than `limit`, so the extra one says whether there are more.
    ///
    /// The state is read first. An import step that lands in between then
    /// shows as still running with a list that may lag one step, and the
    /// next look catches up; read the other way round, a finished import
    /// could show a list from before its last step.
    async fn listing<F>(
        &self,
        owner: UserId,
        limit: u32,
        list: impl FnOnce(u32) -> F,
    ) -> Result<Inbox, EmailError>
    where
        F: std::future::Future<Output = anyhow::Result<Vec<Conversation>>>,
    {
        let now = self.clock.now();
        let record = self.repository.import_record(owner).await?;
        let mailbox_connected = self.access.get(owner, now).await.is_some();
        let stored = self.repository.count(owner).await?;

        let import = match record {
            None => ImportStatus::NeverRun,
            Some(record) => match record.status {
                StoredImportStatus::AccessNotGranted => ImportStatus::AccessNotGranted,
                StoredImportStatus::Failed => ImportStatus::Failed { stored },
                StoredImportStatus::Completed => ImportStatus::Completed {
                    stored,
                    finished_at: record.finished_at.unwrap_or(record.progressed_at),
                },
                StoredImportStatus::Running => {
                    let moving = now - record.progressed_at < IMPORT_STALE_AFTER;

                    if mailbox_connected && moving {
                        ImportStatus::Running {
                            stored,
                            inbox_total: record.inbox_total,
                        }
                    } else {
                        ImportStatus::Paused {
                            stored,
                            inbox_total: record.inbox_total,
                        }
                    }
                }
            },
        };

        let mut conversations = list(limit + 1).await?;
        let has_more = conversations.len() > limit as usize;
        conversations.truncate(limit as usize);

        Ok(Inbox {
            mailbox_connected,
            import,
            conversations,
            has_more,
        })
    }

    /// The key to the owner's mailbox, or the error that tells them to
    /// connect it.
    async fn mailbox_key(&self, owner: UserId) -> Result<MailAccessToken, EmailError> {
        self.access
            .get(owner, self.clock.now())
            .await
            .ok_or(EmailError::MailboxNotConnected)
    }

    /// What a failed call to the mail provider means for the person who
    /// asked for it.
    async fn mail_failure(&self, owner: UserId, error: MailError) -> EmailError {
        match error {
            // The key stopped working before its time (revoked, most
            // likely): drop it so the app stops offering what it cannot do.
            MailError::AccessRejected => {
                self.access.remove(owner).await;
                EmailError::MailboxNotConnected
            }
            MailError::NotFound => EmailError::NotFound,
            MailError::Rejected(reason) => EmailError::SendRejected(reason),
            MailError::TooLarge => EmailError::ForwardTooLarge,
            MailError::HistoryExpired => EmailError::MailUnavailable,
            MailError::RateLimited => EmailError::RateLimited,
            MailError::Unavailable(cause) => {
                tracing::warn!(error = ?cause, "the mail provider is unavailable");
                EmailError::MailUnavailable
            }
        }
    }

    /// The same, for the import steps, which treat a dropped key as a
    /// normal stop rather than an error.
    async fn import_failure(&self, owner: UserId, error: MailError) -> ImportFailure {
        match self.mail_failure(owner, error).await {
            EmailError::MailboxNotConnected => ImportFailure::Disconnected,
            other => ImportFailure::Error(other),
        }
    }
}

impl<P, R, S, I, C> EmailServiceImpl<P, R, S, I, C>
where
    P: MailProvider,
    R: EmailRepository,
    S: MailAccessStore,
    C: Clock,
{
    /// One of the owner's stored emails and its content, fetched from the
    /// mail provider now.
    async fn fetch_content(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> Result<(StoredEmail, MessageContent), EmailError> {
        // Ownership first: someone else's email is "not found" whether or
        // not the caller's mailbox is connected.
        let stored = self
            .repository
            .find(owner, id)
            .await?
            .ok_or(EmailError::NotFound)?;

        let key = self.mailbox_key(owner).await?;

        match self
            .provider
            .message_content(&key, &stored.provider_id)
            .await
        {
            Ok(content) => Ok((stored, content)),
            Err(error) => Err(self.mail_failure(owner, error).await),
        }
    }

    /// Put `mark` on the owner's messages with these provider ids, or take it
    /// off: at the provider first, and in storage once it has accepted.
    /// Callers pass only the owner's own, and only those this changes, so
    /// that nothing to do costs no call to the provider.
    async fn set_mark(
        &self,
        owner: UserId,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> Result<(), EmailError> {
        if provider_ids.is_empty() {
            return Ok(());
        }

        let key = self.mailbox_key(owner).await?;

        // Whole conversations can hold more messages than one call takes.
        for some in provider_ids.chunks(MAX_MARKED) {
            match self.provider.set_mark(&key, some, mark, on).await {
                Ok(()) => {}
                // `mail_failure` reads a refusal as a message not sent.
                Err(MailError::Rejected(reason)) => {
                    tracing::warn!(reason, "the mail provider refused to mark mail");
                    return Err(EmailError::MailUnavailable);
                }
                Err(error) => return Err(self.mail_failure(owner, error).await),
            }

            self.repository.set_mark(owner, some, mark, on).await?;
        }

        Ok(())
    }

    /// Send `email` in the conversation of the owner's email `original`,
    /// carrying it below the text in `style`: fetched whole from the
    /// provider, with its pictures, and forwarded also its attachments.
    async fn send_carrying(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
        style: OriginalStyle,
    ) -> Result<(), EmailError> {
        // Ownership first: someone else's email is not found, and nothing
        // is fetched or sent.
        let (stored, content) = self.fetch_content(owner, original).await?;
        let key = self.mailbox_key(owner).await?;
        let inline_only = style == OriginalStyle::Quote;

        let parts = match self
            .provider
            .message_parts(&key, &stored.provider_id, MAX_FORWARDED_BYTES, inline_only)
            .await
        {
            Ok(parts) => parts,
            Err(error) => return Err(self.mail_failure(owner, error).await),
        };

        let carried = CarriedOriginal::new(&stored.email, &content, parts, style)?;
        let mut email = email.carrying(carried);

        if let Some(thread) = ReplyThread::new(&content.thread) {
            email = email.in_thread(thread);
        }

        match self.provider.send(&key, &email).await {
            Ok(()) => Ok(()),
            Err(error) => Err(self.mail_failure(owner, error).await),
        }
    }

    /// Take the mailbox's position now and restart the import from it. New
    /// mail is counted from here on; everything older is the copy's job.
    ///
    /// The position is taken before any page is read, so a message that
    /// arrives while older mail is being copied is caught by the next check
    /// for new mail rather than falling between the two.
    async fn start_from_now(
        &self,
        owner: UserId,
        key: &MailAccessToken,
    ) -> Result<(), ImportFailure> {
        let position = match self.provider.mailbox_position(key).await {
            Ok(position) => position,
            Err(error) => return Err(self.import_failure(owner, error).await),
        };

        // The labels' names, for the folder menu; mail is copied with
        // their ids.
        self.refresh_labels(owner, key).await;

        self.repository
            .start_from(owner, &position, self.clock.now())
            .await
            .map_err(|error| ImportFailure::Error(error.into()))
    }

    /// Whether the owner's label names have not been read in this process
    /// for [`LABELS_REFRESH_EVERY`].
    fn labels_due(&self, owner: UserId) -> bool {
        let now = self.clock.now();
        self.labels_read_at.lock().map_or(true, |read_at| {
            read_at
                .get(&owner)
                .is_none_or(|at| now - *at >= LABELS_REFRESH_EVERY)
        })
    }

    /// Store the names of the labels the person made, as Gmail has them now.
    /// A failure is logged and left for the next look: the folders work
    /// without label names.
    async fn refresh_labels(&self, owner: UserId, key: &MailAccessToken) {
        let labels = match self.provider.labels(key).await {
            Ok(labels) => labels,
            Err(error) => {
                tracing::warn!(?error, "could not read the mailbox's labels");
                return;
            }
        };

        if let Err(error) = self.repository.replace_labels(owner, &labels).await {
            tracing::warn!(?error, "could not store the mailbox's labels");
            return;
        }

        if let Ok(mut read_at) = self.labels_read_at.lock() {
            read_at.insert(owner, self.clock.now());
        }
    }

    /// Bring the stored copies of these messages in line with the mailbox:
    /// store those in the inbox, drop those that left it.
    async fn refresh_messages(
        &self,
        owner: UserId,
        key: &MailAccessToken,
        ids: &[String],
    ) -> Result<(), ImportFailure> {
        if ids.is_empty() {
            return Ok(());
        }

        let MessageLookup { found, absent } = match self.provider.mailbox_messages(key, ids).await {
            Ok(lookup) => lookup,
            Err(error) => return Err(self.import_failure(owner, error).await),
        };

        let stored = async {
            self.repository.upsert(owner, &found).await?;
            self.repository.delete_by_provider_ids(owner, &absent).await
        };

        stored
            .await
            .map_err(|error| ImportFailure::Error(error.into()))
    }

    async fn try_import_new_mail(&self, owner: UserId) -> Result<NewMail, ImportFailure> {
        let Some(key) = self.access.get(owner, self.clock.now()).await else {
            return Ok(NewMail::Disconnected);
        };

        let history_id = self
            .repository
            .import_record(owner)
            .await
            .map_err(|error| ImportFailure::Error(error.into()))?
            .and_then(|record| record.history_id);

        let Some(history_id) = history_id else {
            self.start_from_now(owner, &key).await?;
            return Ok(NewMail::Checked);
        };

        let changes = match self.provider.changes_since(&key, &history_id).await {
            Ok(changes) => changes,
            Err(MailError::HistoryExpired) => {
                // Gmail keeps about a week of changes. After a longer gap
                // the copy of older mail runs again; messages already
                // stored are skipped, so it costs list calls, not refetches.
                tracing::info!("the mailbox's change log expired; importing afresh");
                self.start_from_now(owner, &key).await?;
                return Ok(NewMail::Checked);
            }
            Err(error) => return Err(self.import_failure(owner, error).await),
        };

        // The label names are read at the first check after a sign-in or a
        // restart, every so often after that, and whenever mail moved (it
        // may be under a label made since the last look).
        if !changes.message_ids.is_empty() || self.labels_due(owner) {
            self.refresh_labels(owner, &key).await;
        }

        self.refresh_messages(owner, &key, &changes.message_ids)
            .await?;

        self.repository
            .save_history_id(owner, &changes.history_id, self.clock.now())
            .await
            .map_err(|error| ImportFailure::Error(error.into()))?;

        Ok(NewMail::Checked)
    }

    async fn try_import_older_mail(&self, owner: UserId) -> Result<Backfill, ImportFailure> {
        let Some(key) = self.access.get(owner, self.clock.now()).await else {
            return Ok(Backfill::Disconnected);
        };

        let read_record = || async {
            self.repository
                .import_record(owner)
                .await
                .map_err(|error| ImportFailure::Error(error.into()))
        };

        let mut record = read_record().await?;

        // Never copy a page before the position is taken: see
        // `start_from_now`.
        if record
            .as_ref()
            .is_none_or(|record| record.history_id.is_none())
        {
            self.start_from_now(owner, &key).await?;
            record = read_record().await?;
        }

        let Some(record) = record else {
            return Err(ImportFailure::Error(EmailError::Internal(anyhow::anyhow!(
                "the import record is missing after taking the position"
            ))));
        };

        if record.older_mail_complete {
            return Ok(Backfill::Done);
        }

        let page = match self
            .provider
            .mailbox_page(&key, record.page_token.as_deref(), OLDER_MAIL_PAGE_SIZE)
            .await
        {
            Ok(page) => page,
            // A page token Gmail no longer accepts: start the walk again
            // from the newest page. Stored messages are skipped.
            Err(MailError::Rejected(reason)) if record.page_token.is_some() => {
                tracing::warn!(
                    reason,
                    "the saved page token was refused; restarting the copy"
                );
                self.repository
                    .restart_older_mail(owner, self.clock.now())
                    .await
                    .map_err(|error| ImportFailure::Error(error.into()))?;
                return Ok(Backfill::More);
            }
            Err(error) => return Err(self.import_failure(owner, error).await),
        };

        let stored = self
            .repository
            .stored_provider_ids(owner, &page.ids)
            .await
            .map_err(|error| ImportFailure::Error(error.into()))?;

        let missing: Vec<String> = page
            .ids
            .into_iter()
            .filter(|id| !stored.contains(id))
            .collect();

        if !missing.is_empty() {
            let lookup = match self.provider.mailbox_messages(&key, &missing).await {
                Ok(lookup) => lookup,
                Err(error) => return Err(self.import_failure(owner, error).await),
            };

            // Insert, not upsert: a message the check for new mail stored
            // meanwhile is fresher than this copy.
            self.repository
                .insert_new(owner, &lookup.found)
                .await
                .map_err(|error| ImportFailure::Error(error.into()))?;
        }

        self.repository
            .save_page_token(owner, page.next_page_token.as_deref(), self.clock.now())
            .await
            .map_err(|error| ImportFailure::Error(error.into()))?;

        Ok(if page.next_page_token.is_some() {
            Backfill::More
        } else {
            Backfill::Done
        })
    }
}

impl<P, R, S, I, C> EmailService for EmailServiceImpl<P, R, S, I, C>
where
    P: MailProvider,
    R: EmailRepository,
    S: MailAccessStore,
    I: ImageFetcher,
    C: Clock,
{
    #[tracing::instrument(skip(self))]
    async fn inbox(&self, owner: UserId, folder: Folder, limit: u32) -> Result<Inbox, EmailError> {
        let limit = limit.clamp(1, MAX_LISTED_EMAILS);
        self.listing(owner, limit, |limit| {
            self.repository.list(owner, folder, limit)
        })
        .await
    }

    #[tracing::instrument(skip(self))]
    async fn label_mail(
        &self,
        owner: UserId,
        label_id: &str,
        limit: u32,
    ) -> Result<Inbox, EmailError> {
        // Only an id of a label the owner has: anything else names nothing.
        let known = is_user_label_id(label_id)
            && self
                .repository
                .label_summaries(owner)
                .await?
                .iter()
                .any(|summary| summary.label.id == label_id);

        if !known {
            return Err(EmailError::NotFound);
        }

        let limit = limit.clamp(1, MAX_LISTED_EMAILS);
        self.listing(owner, limit, |limit| {
            self.repository.list_label(owner, label_id, limit)
        })
        .await
    }

    #[tracing::instrument(skip(self))]
    async fn labels(&self, owner: UserId) -> Result<Vec<LabelSummary>, EmailError> {
        let mut labels = self.repository.label_summaries(owner).await?;
        // Gmail lists labels by name, ignoring case.
        labels.sort_by_cached_key(|summary| summary.label.name.to_lowercase());
        Ok(labels)
    }

    #[tracing::instrument(skip(self))]
    async fn folders(&self, owner: UserId) -> Result<Vec<FolderSummary>, EmailError> {
        Ok(self.repository.folder_summaries(owner).await?)
    }

    #[tracing::instrument(skip(self, access))]
    async fn connect_mailbox(&self, owner: UserId, access: MailAccess) -> Result<(), EmailError> {
        let now = self.clock.now();

        self.access.put(owner, access, now).await;
        self.repository.record_connected(owner, now).await?;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    async fn record_access_not_granted(&self, owner: UserId) -> Result<(), EmailError> {
        // A fresh sign-in without the permission ends any earlier connection.
        self.access.remove(owner).await;
        self.repository
            .record_access_not_granted(owner, self.clock.now())
            .await?;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    async fn disconnect_mailbox(&self, owner: UserId) {
        self.access.remove(owner).await;
    }

    #[tracing::instrument(skip(self))]
    async fn mailbox_access(&self, owner: UserId) -> Result<MailboxAccess, EmailError> {
        // The same reading of the import's state as the inbox, without the
        // conversations.
        let inbox = self.listing(owner, 0, |_| async { Ok(Vec::new()) }).await?;
        let connected_until = self.access.connected_until(owner, self.clock.now()).await;

        Ok(MailboxAccess {
            connected_until,
            import: inbox.import,
        })
    }

    #[tracing::instrument(skip(self))]
    async fn revoke_mailbox(&self, owner: UserId) -> bool {
        let key = self.access.get(owner, self.clock.now()).await;
        // Forget it first: whatever the provider answers, Gyre is done with it.
        self.access.remove(owner).await;

        let Some(key) = key else {
            return false;
        };

        match self.provider.revoke(&key).await {
            Ok(()) => true,
            Err(error) => {
                // The error never carries the key.
                tracing::warn!(?error, "could not withdraw the mailbox permission");
                false
            }
        }
    }

    #[tracing::instrument(skip(self))]
    async fn import_new_mail(&self, owner: UserId) -> Result<NewMail, EmailError> {
        match self.try_import_new_mail(owner).await {
            Ok(outcome) => Ok(outcome),
            Err(ImportFailure::Disconnected) => Ok(NewMail::Disconnected),
            Err(ImportFailure::Error(error)) => Err(error),
        }
    }

    #[tracing::instrument(skip(self))]
    async fn import_older_mail(&self, owner: UserId) -> Result<Backfill, EmailError> {
        match self.try_import_older_mail(owner).await {
            Ok(outcome) => Ok(outcome),
            Err(ImportFailure::Disconnected) => Ok(Backfill::Disconnected),
            Err(ImportFailure::Error(error)) => Err(error),
        }
    }

    #[tracing::instrument(skip(self))]
    async fn record_import_failed(&self, owner: UserId) -> Result<(), EmailError> {
        self.repository
            .record_failed(owner, self.clock.now())
            .await?;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    async fn thread(&self, owner: UserId, id: EmailId) -> Result<Vec<Email>, EmailError> {
        let messages = self
            .repository
            .thread(owner, id)
            .await?
            .ok_or(EmailError::NotFound)?;

        // Shown as the folder the opened message is in would show them: a
        // conversation opened from Spam or Trash shows those messages, and
        // one opened anywhere else leaves them out.
        let opened_from = messages
            .iter()
            .find(|(message, _)| message.id == id)
            .and_then(|(_, labels)| labels.as_deref())
            .and_then(|labels| {
                let has = |label: &str| labels.iter().any(|kept| kept == label);
                if has("SPAM") {
                    Some(Folder::Spam)
                } else if has("TRASH") {
                    Some(Folder::Trash)
                } else {
                    None
                }
            });

        Ok(messages
            .into_iter()
            .filter(|(_, labels)| shown_in_conversation(opened_from, labels.as_deref()))
            .map(|(message, _)| message)
            .collect())
    }

    #[tracing::instrument(skip(self, ids), fields(count = ids.len()))]
    async fn mark_read(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        check_marked(ids)?;
        let unread = self
            .repository
            .provider_ids_where(owner, ids, Mark::Unread, true)
            .await?;
        self.set_mark(owner, &unread, Mark::Unread, false).await
    }

    #[tracing::instrument(skip(self, ids), fields(count = ids.len()))]
    async fn mark_conversations_read(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> Result<(), EmailError> {
        check_marked(ids)?;
        let unread = self
            .repository
            .in_conversations_where(owner, ids, Mark::Unread, true)
            .await?;
        self.set_mark(owner, &unread, Mark::Unread, false).await
    }

    #[tracing::instrument(skip(self, ids), fields(count = ids.len()))]
    async fn mark_unread(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        check_marked(ids)?;
        let read = self
            .repository
            .provider_ids_where(owner, ids, Mark::Unread, false)
            .await?;
        self.set_mark(owner, &read, Mark::Unread, true).await
    }

    #[tracing::instrument(skip(self, ids), fields(count = ids.len()))]
    async fn star(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        check_marked(ids)?;
        let plain = self
            .repository
            .provider_ids_where(owner, ids, Mark::Starred, false)
            .await?;
        self.set_mark(owner, &plain, Mark::Starred, true).await
    }

    #[tracing::instrument(skip(self, ids), fields(count = ids.len()))]
    async fn unstar_conversations(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        check_marked(ids)?;
        let starred = self
            .repository
            .in_conversations_where(owner, ids, Mark::Starred, true)
            .await?;
        self.set_mark(owner, &starred, Mark::Starred, false).await
    }

    #[tracing::instrument(skip(self, ids), fields(count = ids.len()))]
    async fn trash_conversations(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        check_marked(ids)?;
        let kept = self
            .repository
            .in_conversations_where(owner, ids, Mark::Trashed, false)
            .await?;
        self.set_mark(owner, &kept, Mark::Trashed, true).await
    }

    #[tracing::instrument(skip(self))]
    async fn open_email(&self, owner: UserId, id: EmailId) -> Result<OpenedEmail, EmailError> {
        let (stored, content) = self.fetch_content(owner, id).await?;

        Ok(OpenedEmail {
            email: stored.email,
            to: content.to,
            body: content.text,
            has_html: content.html.is_some(),
        })
    }

    #[tracing::instrument(skip(self))]
    async fn email_html(&self, owner: UserId, id: EmailId) -> Result<SafeHtml, EmailError> {
        let (_stored, content) = self.fetch_content(owner, id).await?;

        let html = content.html.ok_or(EmailError::NotFound)?;
        let links = self.image_links.clone();

        // The sender's markup never leaves this function as it arrived, and
        // every image on the sender's server is pointed at this service.
        Ok(SafeHtml::sanitize(&html, move |url| {
            Some(links.reference(owner, id, url))
        }))
    }

    // The address and its signature stay out of the span: an image address
    // often names the person the message was sent to.
    #[tracing::instrument(skip(self, encoded_url, signature))]
    async fn email_image(
        &self,
        owner: UserId,
        id: EmailId,
        encoded_url: &str,
        signature: &str,
    ) -> Result<Image, EmailError> {
        // Only an address this service put into this person's copy of this
        // email is fetched. The signature says so, which is why nothing is
        // looked up first.
        let url = self
            .image_links
            .resolve(owner, id, encoded_url, signature)
            .ok_or(EmailError::NotFound)?;

        let bytes = match self.images.fetch(&url).await {
            Ok(bytes) => bytes,
            Err(error) => {
                match &error {
                    // Worth noticing: an email pointed an image at
                    // somewhere this service must not reach.
                    ImageError::Refused(rule) => {
                        tracing::warn!(rule, "refused to fetch an email's image");
                    }
                    ImageError::TooLarge | ImageError::Unavailable(_) => {
                        tracing::debug!(?error, "could not fetch an email's image");
                    }
                }

                return Err(EmailError::ImageUnavailable);
            }
        };

        // Whatever the server called it, only real image data is passed on.
        let kind = ImageType::sniff(&bytes).ok_or(EmailError::ImageUnavailable)?;

        Ok(Image { kind, bytes })
    }

    #[tracing::instrument(skip(self, email))]
    async fn send_email(&self, owner: UserId, email: OutgoingEmail) -> Result<(), EmailError> {
        let key = self.mailbox_key(owner).await?;

        match self.provider.send(&key, &email).await {
            Ok(()) => Ok(()),
            Err(error) => Err(self.mail_failure(owner, error).await),
        }
    }

    #[tracing::instrument(skip(self, email))]
    async fn send_answer(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        // Finding it for this owner is the ownership check: another
        // person's email is not found, and nothing is sent.
        let (_stored, content) = self.fetch_content(owner, original).await?;

        // Ids the sender wrote that are not plain ids are left out; with no
        // usable conversation id the answer goes out on its own.
        let email = match ReplyThread::new(&content.thread) {
            Some(thread) => email.in_thread(thread),
            None => email,
        };

        self.send_email(owner, email).await
    }

    #[tracing::instrument(skip(self, email))]
    async fn send_forward(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        self.send_carrying(owner, original, email, OriginalStyle::Forward)
            .await
    }

    #[tracing::instrument(skip(self, email))]
    async fn send_reply(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        self.send_carrying(owner, original, email, OriginalStyle::Quote)
            .await
    }
}
