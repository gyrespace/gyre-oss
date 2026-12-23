//! Emails and import records stored in GyreDB (PostgreSQL).
//!
//! Email content (sender, recipients, subject, snippet) is encrypted on the way in and
//! decrypted on the way out with a [`gyre_crypto::cipher::Cipher`]. The
//! database holds only ciphertext for those columns.

use std::sync::Arc;

use anyhow::Context;
use chrono::{DateTime, Utc};
use emails_core::{
    models::{
        Conversation, Email, EmailId, FetchedEmail, Folder, FolderSummary, ImportRecord,
        KEPT_IN_INBOX, LEFT_OUT_OF_INBOX, LabelSummary, LabelledEmail, MailboxPosition, Mark,
        Sender, StoredEmail, StoredImportStatus, UserLabel,
    },
    ports::EmailRepository,
};
use gyre_crypto::cipher::Cipher;
use sqlx::PgPool;
use user_id::UserId;
use uuid::Uuid;

#[cfg(test)]
mod test;

// The encrypted columns. Each name is also part of what a value is
// authenticated with, so a ciphertext cannot be moved between columns.
const SENDER_NAME: &str = "sender_name_enc";
const SENDER_ADDRESS: &str = "sender_address_enc";
const SUBJECT: &str = "subject_enc";
const SNIPPET: &str = "snippet_enc";
const RECIPIENTS: &str = "recipients_enc";
const LABEL_NAME: &str = "label_name_enc";

/// The rules a row's `labels` were filled in by (`emails.labels_version`):
/// 2 keeps the ids of labels the person made as well as system labels. A
/// row below this is read again by the next copy of the mailbox.
const LABELS_VERSION: i16 = 2;

/// Labels travel to the database as one comma-separated string per email,
/// because an array of arrays cannot be unnested into rows. Gmail's system
/// labels, the only ones kept, never contain a comma.
fn joined_labels(email: &FetchedEmail) -> String {
    email.labels.join(",")
}

/// The bytes that name where one encrypted value is stored: whose email it
/// is, which column, and which message. They are authenticated with the
/// value, so a ciphertext copied to another person, column or message fails
/// to open.
///
/// The fields cannot run into each other: the owner has a fixed length,
/// column names contain no `|`, and the provider id comes last. This format
/// is part of every stored value; changing it makes them all unreadable.
fn place(owner: UserId, column: &str, provider_id: &str) -> Vec<u8> {
    format!("gyre.emails.v1|{}|{column}|{provider_id}", owner.0).into_bytes()
}

/// [`EmailRepository`] backed by the `emails` and `email_imports` tables.
#[derive(Clone)]
pub struct PgEmailRepository {
    pool: PgPool,
    cipher: Arc<Cipher>,
}

impl PgEmailRepository {
    /// Create a repository that queries through `pool` and encrypts email
    /// content with `cipher`.
    pub fn new(pool: PgPool, cipher: Cipher) -> Self {
        Self {
            pool,
            cipher: Arc::new(cipher),
        }
    }

    /// Decrypt one stored row into an email.
    fn decrypt(&self, owner: UserId, row: EmailRow) -> anyhow::Result<StoredEmail> {
        let open = |envelope: &[u8], column: &'static str| {
            self.cipher
                .open(envelope, &place(owner, column, &row.provider_id))
                .with_context(|| format!("failed to decrypt {column}"))
        };

        let email = Email {
            id: EmailId(row.id),
            sender: Sender {
                name: open(&row.sender_name_enc, SENDER_NAME)?,
                address: open(&row.sender_address_enc, SENDER_ADDRESS)?,
            },
            subject: open(&row.subject_enc, SUBJECT)?,
            snippet: open(&row.snippet_enc, SNIPPET)?,
            received_at: row.received_at,
            unread: row.unread,
            recipients: match &row.recipients_enc {
                Some(envelope) => open(envelope, RECIPIENTS)?,
                // Copied before recipients were kept.
                None => String::new(),
            },
        };

        Ok(StoredEmail {
            email,
            provider_id: row.provider_id,
        })
    }

    /// Sum up `rows` into conversations: rows of one conversation are next
    /// to each other, oldest first, and conversations come in the order to
    /// list them. A row that will not decrypt (sealed with a key
    /// that is gone, or tampered with) is left out and logged: it must not
    /// take the rest of the list down with it.
    fn conversations(&self, owner: UserId, rows: Vec<EmailRow>) -> Vec<Conversation> {
        let mut conversations = Vec::new();
        let mut current: Option<String> = None;
        let mut messages: Vec<LabelledEmail> = Vec::new();

        for row in rows {
            if current.as_deref() != Some(row.thread_id.as_str()) {
                conversations.extend(Conversation::from_messages(std::mem::take(&mut messages)));
                current = Some(row.thread_id.clone());
            }
            let labels = row.labels.clone();
            match self.decrypt(owner, row) {
                Ok(stored) => messages.push((stored.email, labels)),
                Err(error) => {
                    tracing::error!(?error, "skipped an email that could not be decrypted");
                }
            }
        }
        conversations.extend(Conversation::from_messages(messages));

        conversations
    }

    /// Encrypt one column of `emails`, a value per email.
    fn encrypt_column<'a>(
        &self,
        owner: UserId,
        emails: &'a [FetchedEmail],
        column: &'static str,
        value: impl Fn(&'a FetchedEmail) -> &'a str,
    ) -> anyhow::Result<Vec<Vec<u8>>> {
        emails
            .iter()
            .map(|email| {
                self.cipher
                    .seal(value(email), &place(owner, column, &email.provider_id))
                    .with_context(|| format!("failed to encrypt {column}"))
            })
            .collect()
    }
}

/// The columns of a batch of emails, ready to bind: one array per column,
/// content already encrypted.
struct EmailColumns<'a> {
    provider_ids: Vec<&'a str>,
    thread_ids: Vec<&'a str>,
    sender_names: Vec<Vec<u8>>,
    sender_addresses: Vec<Vec<u8>>,
    subjects: Vec<Vec<u8>>,
    snippets: Vec<Vec<u8>>,
    received_ats: Vec<DateTime<Utc>>,
    unreads: Vec<bool>,
    recipients: Vec<Vec<u8>>,
    labels: Vec<String>,
}

impl PgEmailRepository {
    /// Encrypt `emails` into one array per column. Nothing readable is
    /// bound to a query.
    fn columns<'a>(
        &self,
        owner: UserId,
        emails: &'a [FetchedEmail],
    ) -> anyhow::Result<EmailColumns<'a>> {
        Ok(EmailColumns {
            provider_ids: emails.iter().map(|e| e.provider_id.as_str()).collect(),
            thread_ids: emails.iter().map(|e| e.thread_id.as_str()).collect(),
            sender_names: self.encrypt_column(owner, emails, SENDER_NAME, |e| &e.sender.name)?,
            sender_addresses: self
                .encrypt_column(owner, emails, SENDER_ADDRESS, |e| &e.sender.address)?,
            subjects: self.encrypt_column(owner, emails, SUBJECT, |e| &e.subject)?,
            snippets: self.encrypt_column(owner, emails, SNIPPET, |e| &e.snippet)?,
            received_ats: emails.iter().map(|e| e.received_at).collect(),
            unreads: emails.iter().map(|e| e.unread).collect(),
            recipients: self.encrypt_column(owner, emails, RECIPIENTS, |e| &e.recipients)?,
            labels: emails.iter().map(joined_labels).collect(),
        })
    }
}

/// The one label a conversation's messages must carry to be shown in
/// `folder`: Spam and Trash show their own; everywhere else shows the rest
/// (`None`). The same rule as `emails_core::models::shown_in_conversation`.
fn shown_only(folder: Folder) -> Option<&'static str> {
    match folder {
        Folder::Spam => Some("SPAM"),
        Folder::Trash => Some("TRASH"),
        _ => None,
    }
}

/// The categories `folder` leaves out: Inbox leaves out Social,
/// Promotions and Forums. The same rule as `Folder::contains`.
fn left_out(folder: Folder) -> Vec<&'static str> {
    if folder == Folder::Inbox {
        LEFT_OUT_OF_INBOX.to_vec()
    } else {
        Vec::new()
    }
}

/// The labels that keep mail in `folder` even in a category it leaves out:
/// starred and important mail stays in Inbox.
fn kept_in(folder: Folder) -> Vec<&'static str> {
    if folder == Folder::Inbox {
        KEPT_IN_INBOX.to_vec()
    } else {
        Vec::new()
    }
}

/// One row of `emails`, content still encrypted.
struct EmailRow {
    id: Uuid,
    provider_id: String,
    sender_name_enc: Vec<u8>,
    sender_address_enc: Vec<u8>,
    subject_enc: Vec<u8>,
    snippet_enc: Vec<u8>,
    received_at: DateTime<Utc>,
    unread: bool,
    recipients_enc: Option<Vec<u8>>,
    thread_id: String,
    labels: Option<Vec<String>>,
}

/// One row of `email_imports`.
struct ImportRow {
    status: String,
    started_at: DateTime<Utc>,
    progressed_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    history_id: Option<String>,
    page_token: Option<String>,
    older_mail_complete: bool,
    inbox_total: Option<i32>,
}

// The `status` column's values. The table's CHECK constraint lists the same.
const RUNNING: &str = "running";
const COMPLETED: &str = "completed";
const FAILED: &str = "failed";
const ACCESS_NOT_GRANTED: &str = "access_not_granted";

impl TryFrom<ImportRow> for ImportRecord {
    type Error = anyhow::Error;

    fn try_from(row: ImportRow) -> anyhow::Result<Self> {
        let status = match row.status.as_str() {
            RUNNING => StoredImportStatus::Running,
            COMPLETED => StoredImportStatus::Completed,
            FAILED => StoredImportStatus::Failed,
            ACCESS_NOT_GRANTED => StoredImportStatus::AccessNotGranted,
            other => anyhow::bail!("unknown import status {other:?}"),
        };

        Ok(Self {
            status,
            started_at: row.started_at,
            progressed_at: row.progressed_at,
            finished_at: row.finished_at,
            history_id: row.history_id,
            page_token: row.page_token,
            older_mail_complete: row.older_mail_complete,
            inbox_total: row.inbox_total.and_then(|total| u32::try_from(total).ok()),
        })
    }
}

/// Fail when an update found no import record to change: every import step
/// runs after `record_connected` created one.
fn updated_a_record(result: sqlx::postgres::PgQueryResult, what: &str) -> anyhow::Result<()> {
    if result.rows_affected() == 0 {
        anyhow::bail!("no import record to {what}");
    }
    Ok(())
}

impl EmailRepository for PgEmailRepository {
    async fn list(
        &self,
        owner: UserId,
        folder: Folder,
        limit: u32,
    ) -> anyhow::Result<Vec<Conversation>> {
        // First the conversations with a message in the folder, newest
        // first by the newest message shown; then all their messages that
        // are shown, to sum each one up.
        let rows = sqlx::query_as!(
            EmailRow,
            r#"
            WITH chosen AS (
                SELECT thread_id, max(received_at) AS latest
                FROM emails
                WHERE owner_id = $1
                  AND thread_id IN (
                      SELECT thread_id FROM emails
                      WHERE owner_id = $1
                        AND (
                              -- A folder with a label: the emails that carry
                              -- it, less those in categories the folder
                              -- leaves out unless a label keeps them (Inbox
                              -- keeps starred and important mail).
                              ($2::text IS NOT NULL AND $2 = ANY(labels)
                               AND NOT (labels && $5::text[]
                                        AND NOT labels && $7::text[]))
                              -- All mail: everything but spam and trash.
                           OR ($2 IS NULL AND labels IS NOT NULL
                               AND NOT labels && ARRAY['SPAM', 'TRASH'])
                              -- Copied before folders existed: inbox mail.
                           OR ($3 AND labels IS NULL)
                        )
                  )
                  AND CASE WHEN $6::text IS NULL
                           THEN NOT COALESCE(labels, '{}') && ARRAY['SPAM', 'TRASH']
                           ELSE $6 = ANY(labels) END
                GROUP BY thread_id
                ORDER BY latest DESC, thread_id
                LIMIT $4
            )
            SELECT emails.id, emails.provider_id, emails.sender_name_enc,
                   emails.sender_address_enc, emails.subject_enc, emails.snippet_enc,
                   emails.received_at, emails.unread, emails.recipients_enc,
                   emails.thread_id, emails.labels
            FROM emails
            JOIN chosen ON chosen.thread_id = emails.thread_id
            WHERE emails.owner_id = $1
              AND CASE WHEN $6::text IS NULL
                       THEN NOT COALESCE(emails.labels, '{}') && ARRAY['SPAM', 'TRASH']
                       ELSE $6 = ANY(emails.labels) END
            ORDER BY chosen.latest DESC, emails.thread_id, emails.received_at, emails.id
            "#,
            owner.0,
            folder.label(),
            folder == Folder::Inbox,
            i64::from(limit),
            &left_out(folder) as &[&str],
            shown_only(folder),
            &kept_in(folder) as &[&str],
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to list conversations")?;

        Ok(self.conversations(owner, rows))
    }

    async fn thread(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> anyhow::Result<Option<Vec<LabelledEmail>>> {
        let rows = sqlx::query_as!(
            EmailRow,
            r#"
            SELECT id, provider_id, sender_name_enc, sender_address_enc, subject_enc,
                   snippet_enc, received_at, unread, recipients_enc, thread_id, labels
            FROM emails
            WHERE owner_id = $1
              AND thread_id = (SELECT thread_id FROM emails WHERE owner_id = $1 AND id = $2)
            ORDER BY received_at, id
            "#,
            owner.0,
            id.0,
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to read a conversation")?;

        if rows.is_empty() {
            return Ok(None);
        }

        let mut messages = Vec::with_capacity(rows.len());
        for row in rows {
            let labels = row.labels.clone();
            match self.decrypt(owner, row) {
                Ok(stored) => messages.push((stored.email, labels)),
                Err(error) => {
                    tracing::error!(?error, "skipped an email that could not be decrypted");
                }
            }
        }

        Ok(Some(messages))
    }

    async fn folder_summaries(&self, owner: UserId) -> anyhow::Result<Vec<FolderSummary>> {
        let slugs: Vec<&str> = Folder::ALL.iter().map(|folder| folder.slug()).collect();
        let labels: Vec<Option<&str>> = Folder::ALL.iter().map(|folder| folder.label()).collect();

        // Every folder at once, with the same rules as `list`, counting
        // conversations as Gmail does.
        let rows = sqlx::query!(
            r#"
            SELECT folder.slug AS "slug!",
                   count(DISTINCT emails.thread_id) AS "total!",
                   count(DISTINCT emails.thread_id) FILTER (WHERE emails.unread) AS "unread!"
            FROM UNNEST($2::text[], $3::text[]) AS folder (slug, label)
            LEFT JOIN emails
              ON emails.owner_id = $1
             AND (
                    (folder.label IS NOT NULL AND folder.label = ANY(emails.labels)
                     AND NOT (folder.label = 'INBOX' AND emails.labels && $4::text[]
                              AND NOT emails.labels && $5::text[]))
                 OR (folder.label IS NULL AND emails.labels IS NOT NULL
                     AND NOT emails.labels && ARRAY['SPAM', 'TRASH'])
                 OR (folder.label = 'INBOX' AND emails.labels IS NULL)
             )
            GROUP BY folder.slug
            "#,
            owner.0,
            &slugs as &[&str],
            &labels as &[Option<&str>],
            &LEFT_OUT_OF_INBOX as &[&str],
            &KEPT_IN_INBOX as &[&str],
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to count emails per folder")?;

        Folder::ALL
            .into_iter()
            .map(|folder| {
                let row = rows
                    .iter()
                    .find(|row| row.slug == folder.slug())
                    .with_context(|| format!("no count for {}", folder.slug()))?;

                Ok(FolderSummary {
                    folder,
                    total: u32::try_from(row.total).unwrap_or(u32::MAX),
                    unread: u32::try_from(row.unread).unwrap_or(u32::MAX),
                })
            })
            .collect()
    }

    async fn list_label(
        &self,
        owner: UserId,
        label_id: &str,
        limit: u32,
    ) -> anyhow::Result<Vec<Conversation>> {
        let rows = sqlx::query_as!(
            EmailRow,
            r#"
            WITH chosen AS (
                SELECT thread_id, max(received_at) AS latest
                FROM emails
                WHERE owner_id = $1
                  AND thread_id IN (
                      SELECT thread_id FROM emails WHERE owner_id = $1 AND $2 = ANY(labels)
                  )
                  AND NOT COALESCE(labels, '{}') && ARRAY['SPAM', 'TRASH']
                GROUP BY thread_id
                ORDER BY latest DESC, thread_id
                LIMIT $3
            )
            SELECT emails.id, emails.provider_id, emails.sender_name_enc,
                   emails.sender_address_enc, emails.subject_enc, emails.snippet_enc,
                   emails.received_at, emails.unread, emails.recipients_enc,
                   emails.thread_id, emails.labels
            FROM emails
            JOIN chosen ON chosen.thread_id = emails.thread_id
            WHERE emails.owner_id = $1
              AND NOT COALESCE(emails.labels, '{}') && ARRAY['SPAM', 'TRASH']
            ORDER BY chosen.latest DESC, emails.thread_id, emails.received_at, emails.id
            "#,
            owner.0,
            label_id,
            i64::from(limit),
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to list a label's conversations")?;

        Ok(self.conversations(owner, rows))
    }

    async fn replace_labels(&self, owner: UserId, labels: &[UserLabel]) -> anyhow::Result<()> {
        let ids: Vec<&str> = labels.iter().map(|label| label.id.as_str()).collect();
        let names = labels
            .iter()
            .map(|label| {
                self.cipher
                    .seal(&label.name, &place(owner, LABEL_NAME, &label.id))
                    .context("failed to encrypt a label name")
            })
            .collect::<anyhow::Result<Vec<Vec<u8>>>>()?;

        // All at once: the menu sees the old labels or the new, never none.
        let mut transaction = self.pool.begin().await?;

        sqlx::query!("DELETE FROM email_labels WHERE owner_id = $1", owner.0)
            .execute(&mut *transaction)
            .await
            .context("failed to clear labels")?;

        sqlx::query!(
            r#"
            INSERT INTO email_labels (owner_id, label_id, name_enc)
            SELECT $1::uuid, * FROM UNNEST($2::text[], $3::bytea[])
            "#,
            owner.0,
            &ids as &[&str],
            &names,
        )
        .execute(&mut *transaction)
        .await
        .context("failed to store labels")?;

        transaction
            .commit()
            .await
            .context("failed to store labels")?;
        Ok(())
    }

    async fn label_summaries(&self, owner: UserId) -> anyhow::Result<Vec<LabelSummary>> {
        let rows = sqlx::query!(
            r#"
            SELECT email_labels.label_id,
                   email_labels.name_enc,
                   count(DISTINCT emails.thread_id) AS "total!",
                   count(DISTINCT emails.thread_id) FILTER (WHERE emails.unread) AS "unread!"
            FROM email_labels
            LEFT JOIN emails
              ON emails.owner_id = email_labels.owner_id
             AND email_labels.label_id = ANY(emails.labels)
            WHERE email_labels.owner_id = $1
            GROUP BY email_labels.label_id, email_labels.name_enc
            "#,
            owner.0,
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to count emails per label")?;

        let mut labels = Vec::with_capacity(rows.len());

        for row in rows {
            let place = place(owner, LABEL_NAME, &row.label_id);
            // As with emails: a name that will not open is left out and
            // logged rather than taking the menu down.
            match self.cipher.open(&row.name_enc, &place) {
                Ok(name) => labels.push(LabelSummary {
                    label: UserLabel {
                        id: row.label_id,
                        name,
                    },
                    total: u32::try_from(row.total).unwrap_or(u32::MAX),
                    unread: u32::try_from(row.unread).unwrap_or(u32::MAX),
                }),
                Err(error) => {
                    tracing::error!(?error, "skipped a label name that could not be decrypted");
                }
            }
        }

        Ok(labels)
    }

    async fn count(&self, owner: UserId) -> anyhow::Result<u32> {
        let count = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM emails WHERE owner_id = $1"#,
            owner.0,
        )
        .fetch_one(&self.pool)
        .await
        .context("failed to count emails")?;

        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    async fn find(&self, owner: UserId, id: EmailId) -> anyhow::Result<Option<StoredEmail>> {
        let row = sqlx::query_as!(
            EmailRow,
            r#"
            SELECT id, provider_id, sender_name_enc, sender_address_enc, subject_enc,
                   snippet_enc, received_at, unread, recipients_enc, thread_id, labels
            FROM emails
            WHERE owner_id = $1 AND id = $2
            "#,
            owner.0,
            id.0,
        )
        .fetch_optional(&self.pool)
        .await
        .context("failed to find the email")?;

        row.map(|row| self.decrypt(owner, row)).transpose()
    }

    async fn provider_ids_where(
        &self,
        owner: UserId,
        ids: &[EmailId],
        mark: Mark,
        on: bool,
    ) -> anyhow::Result<Vec<String>> {
        let ids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();

        // Whether an email is unread has a column of its own, which is right
        // even for rows whose labels were never kept.
        sqlx::query_scalar!(
            "SELECT provider_id FROM emails
             WHERE owner_id = $1 AND id = ANY($2)
               AND CASE WHEN $3::text = 'UNREAD' THEN unread
                        ELSE $3 = ANY(COALESCE(labels, '{}')) END = $4",
            owner.0,
            &ids,
            mark.label(),
            on,
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to look up emails by their marks")
    }

    async fn in_conversations_where(
        &self,
        owner: UserId,
        ids: &[EmailId],
        mark: Mark,
        on: bool,
    ) -> anyhow::Result<Vec<String>> {
        let ids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();

        // Both sides are the owner's: two people can have conversations
        // with the same Gmail id.
        sqlx::query_scalar!(
            r#"
            SELECT DISTINCT message.provider_id
            FROM emails AS named
            JOIN emails AS message
              ON message.owner_id = named.owner_id AND message.thread_id = named.thread_id
            WHERE named.owner_id = $1 AND named.id = ANY($2)
              AND CASE WHEN $3::text = 'UNREAD' THEN message.unread
                       ELSE $3 = ANY(COALESCE(message.labels, '{}')) END = $4
              AND ('SPAM' = ANY(COALESCE(message.labels, '{}')))
                = ('SPAM' = ANY(COALESCE(named.labels, '{}')))
              AND ('TRASH' = ANY(COALESCE(message.labels, '{}')))
                = ('TRASH' = ANY(COALESCE(named.labels, '{}')))
            "#,
            owner.0,
            &ids,
            mark.label(),
            on,
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to look up messages in conversations by their marks")
    }

    async fn set_mark(
        &self,
        owner: UserId,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> anyhow::Result<()> {
        // Labels that were never kept (NULL) stay so: adding one would make
        // the row look as if all of them were known.
        sqlx::query!(
            "UPDATE emails
             SET unread = CASE WHEN $3::text = 'UNREAD' THEN $4 ELSE unread END,
                 labels = CASE
                     WHEN $4 AND labels IS NOT NULL
                     THEN ARRAY(
                         SELECT label FROM unnest(labels) AS label
                         WHERE label <> $3 AND label <> ALL($5::text[])
                     ) || $3
                     ELSE array_remove(labels, $3)
                 END
             WHERE owner_id = $1 AND provider_id = ANY($2)",
            owner.0,
            provider_ids,
            mark.label(),
            on,
            mark.replaces() as &[&str],
        )
        .execute(&self.pool)
        .await
        .context("failed to mark emails")?;

        Ok(())
    }

    async fn stored_provider_ids(
        &self,
        owner: UserId,
        provider_ids: &[String],
    ) -> anyhow::Result<Vec<String>> {
        sqlx::query_scalar!(
            // Rows copied before folders existed are not counted as stored:
            // the copy of the mailbox fills in their labels.
            "SELECT provider_id FROM emails
             WHERE owner_id = $1 AND provider_id = ANY($2) AND labels IS NOT NULL
               AND labels_version >= $3",
            owner.0,
            provider_ids,
            LABELS_VERSION,
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to look up stored emails")
    }

    async fn insert_new(&self, owner: UserId, emails: &[FetchedEmail]) -> anyhow::Result<()> {
        if emails.is_empty() {
            return Ok(());
        }

        let columns = self.columns(owner, emails)?;

        sqlx::query!(
            r#"
            INSERT INTO emails (
                owner_id, provider_id, thread_id, sender_name_enc, sender_address_enc,
                subject_enc, snippet_enc, received_at, unread, recipients_enc, labels,
                labels_version
            )
            SELECT $1::uuid, provider_id, thread_id, sender_name, sender_address, subject,
                   snippet, received_at, unread, recipients, string_to_array(labels, ','),
                   $12
            FROM UNNEST(
                $2::text[], $3::text[], $4::bytea[], $5::bytea[],
                $6::bytea[], $7::bytea[], $8::timestamptz[], $9::bool[],
                $10::bytea[], $11::text[]
            ) AS fetched (
                provider_id, thread_id, sender_name, sender_address, subject, snippet,
                received_at, unread, recipients, labels
            )
            -- A row already stored is left as it is, unless it was copied
            -- under older rules (before folders, or before labels the
            -- person made were kept): then it is filled in.
            ON CONFLICT (owner_id, provider_id) DO UPDATE
            SET thread_id = EXCLUDED.thread_id,
                sender_name_enc = EXCLUDED.sender_name_enc,
                sender_address_enc = EXCLUDED.sender_address_enc,
                subject_enc = EXCLUDED.subject_enc,
                snippet_enc = EXCLUDED.snippet_enc,
                received_at = EXCLUDED.received_at,
                unread = EXCLUDED.unread,
                recipients_enc = EXCLUDED.recipients_enc,
                labels = EXCLUDED.labels,
                labels_version = EXCLUDED.labels_version
            WHERE emails.labels IS NULL OR emails.labels_version < EXCLUDED.labels_version
            "#,
            owner.0,
            &columns.provider_ids as &[&str],
            &columns.thread_ids as &[&str],
            &columns.sender_names,
            &columns.sender_addresses,
            &columns.subjects,
            &columns.snippets,
            &columns.received_ats,
            &columns.unreads,
            &columns.recipients,
            &columns.labels,
            LABELS_VERSION,
        )
        .execute(&self.pool)
        .await
        .context("failed to insert emails")?;

        Ok(())
    }

    async fn upsert(&self, owner: UserId, emails: &[FetchedEmail]) -> anyhow::Result<()> {
        if emails.is_empty() {
            return Ok(());
        }

        let columns = self.columns(owner, emails)?;

        // Re-encrypting an unchanged value is harmless: it is bound to the
        // same owner, column and message.
        sqlx::query!(
            r#"
            INSERT INTO emails (
                owner_id, provider_id, thread_id, sender_name_enc, sender_address_enc,
                subject_enc, snippet_enc, received_at, unread, recipients_enc, labels,
                labels_version
            )
            SELECT $1::uuid, provider_id, thread_id, sender_name, sender_address, subject,
                   snippet, received_at, unread, recipients, string_to_array(labels, ','),
                   $12
            FROM UNNEST(
                $2::text[], $3::text[], $4::bytea[], $5::bytea[],
                $6::bytea[], $7::bytea[], $8::timestamptz[], $9::bool[],
                $10::bytea[], $11::text[]
            ) AS fetched (
                provider_id, thread_id, sender_name, sender_address, subject, snippet,
                received_at, unread, recipients, labels
            )
            ON CONFLICT (owner_id, provider_id) DO UPDATE
            SET thread_id = EXCLUDED.thread_id,
                sender_name_enc = EXCLUDED.sender_name_enc,
                sender_address_enc = EXCLUDED.sender_address_enc,
                subject_enc = EXCLUDED.subject_enc,
                snippet_enc = EXCLUDED.snippet_enc,
                received_at = EXCLUDED.received_at,
                unread = EXCLUDED.unread,
                recipients_enc = EXCLUDED.recipients_enc,
                labels = EXCLUDED.labels,
                labels_version = EXCLUDED.labels_version
            "#,
            owner.0,
            &columns.provider_ids as &[&str],
            &columns.thread_ids as &[&str],
            &columns.sender_names,
            &columns.sender_addresses,
            &columns.subjects,
            &columns.snippets,
            &columns.received_ats,
            &columns.unreads,
            &columns.recipients,
            &columns.labels,
            LABELS_VERSION,
        )
        .execute(&self.pool)
        .await
        .context("failed to store emails")?;

        Ok(())
    }

    async fn delete_by_provider_ids(
        &self,
        owner: UserId,
        provider_ids: &[String],
    ) -> anyhow::Result<()> {
        if provider_ids.is_empty() {
            return Ok(());
        }

        sqlx::query!(
            "DELETE FROM emails WHERE owner_id = $1 AND provider_id = ANY($2)",
            owner.0,
            provider_ids,
        )
        .execute(&self.pool)
        .await
        .context("failed to delete emails")?;

        Ok(())
    }

    async fn import_record(&self, owner: UserId) -> anyhow::Result<Option<ImportRecord>> {
        let row = sqlx::query_as!(
            ImportRow,
            r#"
            SELECT status, started_at, progressed_at, finished_at, history_id, page_token,
                   older_mail_complete, inbox_total
            FROM email_imports
            WHERE owner_id = $1
            "#,
            owner.0,
        )
        .fetch_optional(&self.pool)
        .await
        .context("failed to read the import record")?;

        row.map(ImportRecord::try_from).transpose()
    }

    async fn record_connected(&self, owner: UserId, at: DateTime<Utc>) -> anyhow::Result<()> {
        // The cursors are kept: the import resumes where it stopped.
        sqlx::query!(
            r#"
            INSERT INTO email_imports (owner_id, status, started_at, progressed_at)
            VALUES ($1, $2, $3, $3)
            ON CONFLICT (owner_id) DO UPDATE
            SET status = CASE WHEN email_imports.older_mail_complete THEN $4 ELSE $2 END,
                started_at = EXCLUDED.started_at,
                progressed_at = EXCLUDED.progressed_at
            "#,
            owner.0,
            RUNNING,
            at,
            COMPLETED,
        )
        .execute(&self.pool)
        .await
        .context("failed to record the connection")?;

        Ok(())
    }

    async fn record_access_not_granted(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO email_imports (owner_id, status, started_at, progressed_at)
            VALUES ($1, $2, $3, $3)
            ON CONFLICT (owner_id) DO UPDATE
            SET status = EXCLUDED.status,
                started_at = EXCLUDED.started_at
            "#,
            owner.0,
            ACCESS_NOT_GRANTED,
            at,
        )
        .execute(&self.pool)
        .await
        .context("failed to record the missing mail access")?;

        Ok(())
    }

    async fn start_from(
        &self,
        owner: UserId,
        position: &MailboxPosition,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        let inbox_total = position
            .inbox_total
            .map(|total| i32::try_from(total).unwrap_or(i32::MAX));

        let result = sqlx::query!(
            r#"
            UPDATE email_imports
            SET history_id = $2,
                inbox_total = $3,
                page_token = NULL,
                older_mail_complete = false,
                finished_at = NULL,
                status = $4,
                progressed_at = $5
            WHERE owner_id = $1
            "#,
            owner.0,
            position.history_id,
            inbox_total,
            RUNNING,
            at,
        )
        .execute(&self.pool)
        .await
        .context("failed to record the mailbox position")?;

        updated_a_record(result, "start from a position")
    }

    async fn save_history_id(
        &self,
        owner: UserId,
        history_id: &str,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        let result = sqlx::query!(
            "UPDATE email_imports SET history_id = $2, progressed_at = $3 WHERE owner_id = $1",
            owner.0,
            history_id,
            at,
        )
        .execute(&self.pool)
        .await
        .context("failed to save the change-log position")?;

        updated_a_record(result, "save the change-log position in")
    }

    async fn save_page_token(
        &self,
        owner: UserId,
        next_page_token: Option<&str>,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        // No next page: the copy of older mail is complete.
        let result = sqlx::query!(
            r#"
            UPDATE email_imports
            SET page_token = $2,
                progressed_at = $3,
                older_mail_complete = ($2::text IS NULL),
                status = CASE WHEN $2::text IS NULL THEN $4 ELSE $5 END,
                finished_at = CASE WHEN $2::text IS NULL THEN $3 ELSE finished_at END
            WHERE owner_id = $1
            "#,
            owner.0,
            next_page_token,
            at,
            COMPLETED,
            RUNNING,
        )
        .execute(&self.pool)
        .await
        .context("failed to save the import's progress")?;

        updated_a_record(result, "save progress in")
    }

    async fn restart_older_mail(&self, owner: UserId, at: DateTime<Utc>) -> anyhow::Result<()> {
        let result = sqlx::query!(
            "UPDATE email_imports SET page_token = NULL, progressed_at = $2 WHERE owner_id = $1",
            owner.0,
            at,
        )
        .execute(&self.pool)
        .await
        .context("failed to restart the copy of older mail")?;

        updated_a_record(result, "restart")
    }

    async fn record_failed(&self, owner: UserId, at: DateTime<Utc>) -> anyhow::Result<()> {
        let result = sqlx::query!(
            "UPDATE email_imports SET status = $2, progressed_at = $3 WHERE owner_id = $1",
            owner.0,
            FAILED,
            at,
        )
        .execute(&self.pool)
        .await
        .context("failed to record the failed import")?;

        updated_a_record(result, "mark failed")
    }
}
