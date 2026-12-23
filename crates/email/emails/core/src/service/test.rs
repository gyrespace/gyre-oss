use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use chrono::{DateTime, TimeZone, Utc};
use uuid::Uuid;

use gyre_crypto::mac::MacKey;

use super::*;
use crate::images::ImageUrl;
use crate::models::{
    Email, FetchedEmail, Folder, FolderCount, FolderSummary, ImportRecord, LabelSummary,
    LabelledEmail, MAX_MARKED, MAX_OUTGOING_BODY_CHARS, MAX_RECIPIENTS, MAX_SUBJECT_CHARS,
    MailboxChanges, MailboxPage, MailboxPosition, MessagePart, OriginalStyle, Sender, StoredEmail,
    ThreadHeaders, UserLabel, is_kept_label, is_user_label_id,
};

fn lock<T>(mutex: &Mutex<T>) -> anyhow::Result<MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))
}

/// How the fake mailbox answers every call.
#[derive(Clone)]
enum MailboxAnswer {
    /// Works, and the inbox holds exactly these emails (replacing whatever
    /// it held, without recording changes).
    Emails(Vec<FetchedEmail>),
    AccessRejected,
    NotFound,
    Rejected,
    RateLimited,
    Unavailable,
}

/// A small Gmail: an inbox, a change log, and page tokens that are offsets.
#[derive(Default)]
struct Mailbox {
    /// The inbox, in any order; reads sort it newest first.
    emails: Vec<FetchedEmail>,
    /// The change log: `(position, message id)`, oldest first.
    log: Vec<(u64, String)>,
    /// The latest position.
    position: u64,
    /// Positions before this are forgotten, as Gmail forgets old history.
    forgotten_before: u64,
    /// When set, every saved page token is refused.
    refuse_page_tokens: bool,
    /// The labels the person made.
    labels: Vec<UserLabel>,
}

impl Mailbox {
    fn newest_first(&self) -> Vec<FetchedEmail> {
        let mut emails = self.emails.clone();
        emails.sort_by_key(|email| std::cmp::Reverse(email.received_at));
        emails
    }

    fn record_change(&mut self, id: &str) {
        self.position += 1;
        self.log.push((self.position, id.to_owned()));
    }
}

#[derive(Clone)]
struct FakeProvider {
    failure: Arc<Mutex<Option<MailboxAnswer>>>,
    mailbox: Arc<Mutex<Mailbox>>,
    /// Every call, as `"<what> with <token>"`.
    calls: Arc<Mutex<Vec<String>>>,
    sent: Arc<Mutex<Vec<OutgoingEmail>>>,
}

impl FakeProvider {
    fn answering(answer: MailboxAnswer) -> Self {
        let provider = Self {
            failure: Arc::default(),
            mailbox: Arc::default(),
            calls: Arc::default(),
            sent: Arc::default(),
        };
        provider
            .now_answers(answer)
            .expect("a fresh fake is not poisoned");
        provider
    }

    fn now_answers(&self, answer: MailboxAnswer) -> anyhow::Result<()> {
        match answer {
            MailboxAnswer::Emails(emails) => {
                lock(&self.mailbox)?.emails = emails;
                *lock(&self.failure)? = None;
            }
            failure => *lock(&self.failure)? = Some(failure),
        }
        Ok(())
    }

    /// New mail arrives.
    fn deliver(&self, email: FetchedEmail) -> anyhow::Result<()> {
        let mut mailbox = lock(&self.mailbox)?;
        mailbox.record_change(&email.provider_id);
        mailbox.emails.push(email);
        Ok(())
    }

    /// A message is deleted for good.
    fn take_out(&self, provider_id: &str) -> anyhow::Result<()> {
        let mut mailbox = lock(&self.mailbox)?;
        mailbox
            .emails
            .retain(|email| email.provider_id != provider_id);
        mailbox.record_change(provider_id);
        Ok(())
    }

    /// A message is archived in Gmail: it leaves the inbox and stays in the
    /// mailbox.
    fn archive(&self, provider_id: &str) -> anyhow::Result<()> {
        let mut mailbox = lock(&self.mailbox)?;
        for email in &mut mailbox.emails {
            if email.provider_id == provider_id {
                email.labels.retain(|label| label != "INBOX");
            }
        }
        mailbox.record_change(provider_id);
        Ok(())
    }

    /// The person makes a label in Gmail and puts a message under it.
    fn label(&self, provider_id: &str, label: UserLabel) -> anyhow::Result<()> {
        let mut mailbox = lock(&self.mailbox)?;
        for email in &mut mailbox.emails {
            if email.provider_id == provider_id {
                email.labels.push(label.id.clone());
            }
        }
        if !mailbox.labels.contains(&label) {
            mailbox.labels.push(label);
        }
        mailbox.record_change(provider_id);
        Ok(())
    }

    /// A message is read in Gmail.
    fn mark_read(&self, provider_id: &str) -> anyhow::Result<()> {
        self.mark(provider_id, Mark::Unread, false)
    }

    /// A message is marked in Gmail, or the mark is taken off.
    fn mark(&self, provider_id: &str, mark: Mark, on: bool) -> anyhow::Result<()> {
        let mut mailbox = lock(&self.mailbox)?;
        for email in &mut mailbox.emails {
            if email.provider_id == provider_id {
                if mark == Mark::Unread {
                    email.unread = on;
                }
                email.labels.retain(|label| label != mark.label());
                if on {
                    email
                        .labels
                        .retain(|label| !mark.replaces().contains(&label.as_str()));
                    email.labels.push(mark.label().to_owned());
                }
            }
        }
        mailbox.record_change(provider_id);
        Ok(())
    }

    /// Gmail forgets every change made so far.
    fn forget_history(&self) -> anyhow::Result<()> {
        let mut mailbox = lock(&self.mailbox)?;
        mailbox.position += 1;
        mailbox.forgotten_before = mailbox.position;
        Ok(())
    }

    fn refuse_page_tokens(&self, refuse: bool) -> anyhow::Result<()> {
        lock(&self.mailbox)?.refuse_page_tokens = refuse;
        Ok(())
    }

    /// Note the call and return the failure the fake is set to give, if any.
    fn called(&self, what: String, access: &MailAccessToken) -> Result<(), MailError> {
        lock(&self.calls)
            .map_err(MailError::Unavailable)?
            .push(format!("{what} with {}", access.expose()));

        match lock(&self.failure).map_err(MailError::Unavailable)?.clone() {
            None | Some(MailboxAnswer::Emails(_)) => Ok(()),
            Some(MailboxAnswer::AccessRejected) => Err(MailError::AccessRejected),
            Some(MailboxAnswer::NotFound) => Err(MailError::NotFound),
            Some(MailboxAnswer::Rejected) => {
                Err(MailError::Rejected("Invalid To header".to_owned()))
            }
            Some(MailboxAnswer::RateLimited) => Err(MailError::RateLimited),
            Some(MailboxAnswer::Unavailable) => {
                Err(MailError::Unavailable(anyhow::anyhow!("timed out")))
            }
        }
    }

    fn calls_matching(&self, prefix: &str) -> anyhow::Result<Vec<String>> {
        Ok(lock(&self.calls)?
            .iter()
            .filter(|call| call.starts_with(prefix))
            .cloned()
            .collect())
    }
}

impl MailProvider for FakeProvider {
    async fn mailbox_position(
        &self,
        access: &MailAccessToken,
    ) -> Result<MailboxPosition, MailError> {
        self.called("position".to_owned(), access)?;
        let mailbox = lock(&self.mailbox).map_err(MailError::Unavailable)?;

        Ok(MailboxPosition {
            history_id: mailbox.position.to_string(),
            inbox_total: u32::try_from(mailbox.emails.len()).ok(),
        })
    }

    async fn mailbox_page(
        &self,
        access: &MailAccessToken,
        page_token: Option<&str>,
        size: u32,
    ) -> Result<MailboxPage, MailError> {
        self.called(
            format!("page {} {size}", page_token.unwrap_or("start")),
            access,
        )?;
        let mailbox = lock(&self.mailbox).map_err(MailError::Unavailable)?;

        if page_token.is_some() && mailbox.refuse_page_tokens {
            return Err(MailError::Rejected("Invalid pageToken".to_owned()));
        }

        let offset: usize = page_token
            .and_then(|token| token.strip_prefix('p'))
            .and_then(|offset| offset.parse().ok())
            .unwrap_or(0);
        let all = mailbox.newest_first();
        let end = (offset + size as usize).min(all.len());

        Ok(MailboxPage {
            ids: all
                .get(offset..end)
                .unwrap_or_default()
                .iter()
                .map(|email| email.provider_id.clone())
                .collect(),
            next_page_token: (end < all.len()).then(|| format!("p{end}")),
        })
    }

    async fn changes_since(
        &self,
        access: &MailAccessToken,
        history_id: &str,
    ) -> Result<MailboxChanges, MailError> {
        self.called(format!("changes since {history_id}"), access)?;
        let mailbox = lock(&self.mailbox).map_err(MailError::Unavailable)?;

        let since: u64 = history_id
            .parse()
            .map_err(|_| MailError::Rejected("bad history id".to_owned()))?;

        if since < mailbox.forgotten_before {
            return Err(MailError::HistoryExpired);
        }

        let mut message_ids: Vec<String> = Vec::new();
        for (position, id) in &mailbox.log {
            if *position > since && !message_ids.contains(id) {
                message_ids.push(id.clone());
            }
        }

        Ok(MailboxChanges {
            message_ids,
            history_id: mailbox.position.to_string(),
        })
    }

    async fn mailbox_messages(
        &self,
        access: &MailAccessToken,
        ids: &[String],
    ) -> Result<MessageLookup, MailError> {
        self.called(format!("lookup {}", ids.len()), access)?;
        let mailbox = lock(&self.mailbox).map_err(MailError::Unavailable)?;

        let mut lookup = MessageLookup::default();
        for id in ids {
            match mailbox.emails.iter().find(|email| &email.provider_id == id) {
                Some(email) => lookup.found.push(email.clone()),
                None => lookup.absent.push(id.clone()),
            }
        }
        Ok(lookup)
    }

    async fn labels(&self, access: &MailAccessToken) -> Result<Vec<UserLabel>, MailError> {
        self.called("labels".to_owned(), access)?;
        Ok(lock(&self.mailbox)
            .map_err(MailError::Unavailable)?
            .labels
            .clone())
    }

    async fn message_content(
        &self,
        access: &MailAccessToken,
        provider_id: &str,
    ) -> Result<MessageContent, MailError> {
        self.called(format!("open {provider_id}"), access)?;

        // Messages whose id mentions "plain" have no HTML version.
        let html = (!provider_id.contains("plain")).then(|| {
            format!(
                r#"<p>Full <b>HTML</b> of {provider_id}</p><script>alert(1)</script><img src="https://tracker.example/open.gif">"#
            )
        });

        Ok(MessageContent {
            to: "me@example.com".to_owned(),
            text: format!("Full text of {provider_id}"),
            html,
            thread: ThreadHeaders {
                thread_id: "18c2f0a1b2c3d4e5".to_owned(),
                message_id: format!("<{provider_id}@mail.example>"),
                references: "<start@mail.example>".to_owned(),
            },
        })
    }

    async fn message_parts(
        &self,
        access: &MailAccessToken,
        provider_id: &str,
        max_bytes: usize,
        inline_only: bool,
    ) -> Result<Vec<MessagePart>, MailError> {
        self.called(format!("parts of {provider_id}"), access)?;

        // Messages whose id mentions "huge" have more than may be forwarded.
        let size = if provider_id.contains("huge") {
            max_bytes + 1
        } else {
            4
        };
        if size > max_bytes {
            return Err(MailError::TooLarge);
        }

        let parts = vec![
            MessagePart {
                mime_type: "image/png".to_owned(),
                filename: "logo.png".to_owned(),
                content_id: "<logo@mail.example>".to_owned(),
                inline: true,
                data: b"\x89PNG".to_vec(),
            },
            MessagePart {
                mime_type: "application/pdf; name=\"report.pdf\"".to_owned(),
                filename: "report\r\nBcc: x.pdf".to_owned(),
                content_id: String::new(),
                inline: false,
                data: b"%PDF".to_vec(),
            },
        ];

        Ok(parts
            .into_iter()
            .filter(|part| !inline_only || part.inline)
            .collect())
    }

    async fn set_mark(
        &self,
        access: &MailAccessToken,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> Result<(), MailError> {
        let what = match (mark, on) {
            (Mark::Unread, true) => "mark unread",
            (Mark::Unread, false) => "mark read",
            (Mark::Starred, true) => "star",
            (Mark::Starred, false) => "unstar",
            (Mark::Trashed, true) => "trash",
            (Mark::Trashed, false) => "restore",
        };
        self.called(format!("{what} {}", provider_ids.len()), access)?;
        for id in provider_ids {
            self.mark(id, mark, on).map_err(MailError::Unavailable)?;
        }
        Ok(())
    }

    async fn send(&self, access: &MailAccessToken, email: &OutgoingEmail) -> Result<(), MailError> {
        self.called("send".to_owned(), access)?;

        lock(&self.sent)
            .map_err(MailError::Unavailable)?
            .push(email.clone());
        Ok(())
    }

    async fn revoke(&self, access: &MailAccessToken) -> Result<(), MailError> {
        self.called("revoke".to_owned(), access)
    }
}

#[derive(Clone, Default)]
struct FakeRepository {
    emails: Arc<Mutex<HashMap<UserId, Vec<StoredEmail>>>>,
    /// The labels stored with each email, by provider id.
    labels: Arc<Mutex<HashMap<String, Vec<String>>>>,
    /// The conversation each email is in, by provider id.
    threads: Arc<Mutex<HashMap<String, String>>>,
    /// The names of the labels each owner made.
    user_labels: Arc<Mutex<HashMap<UserId, Vec<UserLabel>>>>,
    records: Arc<Mutex<HashMap<UserId, ImportRecord>>>,
    /// When set, every write fails.
    storage_down: Arc<AtomicBool>,
}

impl FakeRepository {
    /// The owner's conversations with a message for which `inside` holds,
    /// newest first, summed up from the messages shown in `folder`.
    fn conversations(
        &self,
        owner: UserId,
        limit: u32,
        folder: Option<Folder>,
        inside: impl Fn(Option<&[String]>) -> bool,
    ) -> anyhow::Result<Vec<Conversation>> {
        let labels = lock(&self.labels)?;
        let threads = lock(&self.threads)?;
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();
        let labels_of = |s: &StoredEmail| labels.get(&s.provider_id).map(Vec::as_slice);

        let mut chosen: Vec<&String> = Vec::new();
        for s in mine.iter().filter(|s| inside(labels_of(s))) {
            if let Some(thread) = threads.get(&s.provider_id)
                && !chosen.contains(&thread)
            {
                chosen.push(thread);
            }
        }

        let mut conversations: Vec<Conversation> = chosen
            .into_iter()
            .filter_map(|thread| {
                let mut messages: Vec<LabelledEmail> = mine
                    .iter()
                    .filter(|s| threads.get(&s.provider_id) == Some(thread))
                    .filter(|s| shown_in_conversation(folder, labels_of(s)))
                    .map(|s| (s.email.clone(), labels_of(s).map(<[String]>::to_vec)))
                    .collect();
                messages.sort_by_key(|(email, _)| email.received_at);
                Conversation::from_messages(messages)
            })
            .collect();
        conversations.sort_by_key(|c| std::cmp::Reverse(c.latest.received_at));
        conversations.truncate(limit as usize);
        Ok(conversations)
    }

    /// Whether a stored email carries `mark`.
    fn carries(labels: &HashMap<String, Vec<String>>, stored: &StoredEmail, mark: Mark) -> bool {
        match mark {
            Mark::Unread => stored.email.unread,
            Mark::Starred | Mark::Trashed => labels
                .get(&stored.provider_id)
                .is_some_and(|kept| kept.iter().any(|label| label == mark.label())),
        }
    }

    fn writable(&self) -> anyhow::Result<()> {
        if self.storage_down.load(Ordering::SeqCst) {
            anyhow::bail!("database is down");
        }
        Ok(())
    }

    fn stored(email: &FetchedEmail, id: EmailId) -> StoredEmail {
        StoredEmail {
            provider_id: email.provider_id.clone(),
            email: Email {
                id,
                sender: email.sender.clone(),
                subject: email.subject.clone(),
                snippet: email.snippet.clone(),
                received_at: email.received_at,
                unread: email.unread,
                recipients: email.recipients.clone(),
            },
        }
    }

    fn store(&self, owner: UserId, emails: &[FetchedEmail], replace: bool) -> anyhow::Result<()> {
        self.writable()?;
        let mut all = lock(&self.emails)?;
        let mine = all.entry(owner).or_default();
        let mut labels = lock(&self.labels)?;
        let mut threads = lock(&self.threads)?;

        for email in emails {
            threads.insert(email.provider_id.clone(), email.thread_id.clone());
            let stored_already = mine
                .iter()
                .any(|stored| stored.provider_id == email.provider_id);
            if replace || !stored_already {
                labels.insert(email.provider_id.clone(), email.labels.clone());
            }

            match mine
                .iter_mut()
                .find(|stored| stored.provider_id == email.provider_id)
            {
                Some(existing) if replace => {
                    *existing = Self::stored(email, existing.email.id);
                }
                Some(_) => {}
                None => mine.push(Self::stored(email, EmailId(Uuid::now_v7()))),
            }
        }
        Ok(())
    }

    /// Change the owner's record, which must exist.
    fn update(&self, owner: UserId, change: impl FnOnce(&mut ImportRecord)) -> anyhow::Result<()> {
        self.writable()?;
        let mut records = lock(&self.records)?;
        let record = records
            .get_mut(&owner)
            .ok_or_else(|| anyhow::anyhow!("no import record"))?;
        change(record);
        Ok(())
    }

    fn record(&self, owner: UserId) -> anyhow::Result<ImportRecord> {
        lock(&self.records)?
            .get(&owner)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no import record"))
    }

    /// Insert or change the owner's record.
    fn upsert_record(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
        change: impl FnOnce(&mut ImportRecord),
    ) -> anyhow::Result<()> {
        self.writable()?;
        let mut records = lock(&self.records)?;
        let record = records.entry(owner).or_insert(ImportRecord {
            status: StoredImportStatus::Running,
            started_at: at,
            progressed_at: at,
            finished_at: None,
            history_id: None,
            page_token: None,
            older_mail_complete: false,
            inbox_total: None,
        });
        change(record);
        Ok(())
    }
}

impl EmailRepository for FakeRepository {
    async fn list(
        &self,
        owner: UserId,
        folder: Folder,
        limit: u32,
    ) -> anyhow::Result<Vec<Conversation>> {
        self.conversations(owner, limit, Some(folder), |labels| folder.contains(labels))
    }

    async fn thread(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> anyhow::Result<Option<Vec<LabelledEmail>>> {
        let labels = lock(&self.labels)?;
        let threads = lock(&self.threads)?;
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();

        let Some(opened) = mine.iter().find(|s| s.email.id == id) else {
            return Ok(None);
        };
        let thread = threads.get(&opened.provider_id);

        let mut messages: Vec<LabelledEmail> = mine
            .iter()
            .filter(|s| threads.get(&s.provider_id) == thread)
            .map(|s| (s.email.clone(), labels.get(&s.provider_id).cloned()))
            .collect();
        messages.sort_by_key(|(email, _)| email.received_at);
        Ok(Some(messages))
    }

    async fn folder_summaries(&self, owner: UserId) -> anyhow::Result<Vec<FolderSummary>> {
        let labels = lock(&self.labels)?;
        let threads = lock(&self.threads)?;
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();

        Folder::ALL
            .into_iter()
            .map(|folder| {
                let inside: Vec<&StoredEmail> = mine
                    .iter()
                    .filter(|s| folder.contains(labels.get(&s.provider_id).map(Vec::as_slice)))
                    .collect();
                // Conversations, as Gmail counts them.
                let distinct = |emails: Vec<&&StoredEmail>| {
                    let mut seen: Vec<Option<&String>> = Vec::new();
                    for s in emails {
                        let thread = threads.get(&s.provider_id);
                        if !seen.contains(&thread) {
                            seen.push(thread);
                        }
                    }
                    u32::try_from(seen.len())
                };
                Ok(FolderSummary {
                    folder,
                    total: distinct(inside.iter().collect())?,
                    unread: distinct(inside.iter().filter(|s| s.email.unread).collect())?,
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
        self.conversations(owner, limit, None, |labels| {
            labels.is_some_and(|kept| kept.iter().any(|label| label == label_id))
        })
    }

    async fn replace_labels(&self, owner: UserId, labels: &[UserLabel]) -> anyhow::Result<()> {
        self.writable()?;
        lock(&self.user_labels)?.insert(owner, labels.to_vec());
        Ok(())
    }

    async fn label_summaries(&self, owner: UserId) -> anyhow::Result<Vec<LabelSummary>> {
        let kept = lock(&self.labels)?;
        let threads = lock(&self.threads)?;
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();

        lock(&self.user_labels)?
            .get(&owner)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|label| {
                let carrying: Vec<&StoredEmail> = mine
                    .iter()
                    .filter(|s| {
                        kept.get(&s.provider_id)
                            .is_some_and(|ids| ids.contains(&label.id))
                    })
                    .collect();
                let distinct = |emails: Vec<&&StoredEmail>| {
                    let mut seen: Vec<Option<&String>> = Vec::new();
                    for s in emails {
                        let thread = threads.get(&s.provider_id);
                        if !seen.contains(&thread) {
                            seen.push(thread);
                        }
                    }
                    u32::try_from(seen.len())
                };
                Ok(LabelSummary {
                    total: distinct(carrying.iter().collect())?,
                    unread: distinct(carrying.iter().filter(|s| s.email.unread).collect())?,
                    label,
                })
            })
            .collect()
    }

    async fn count(&self, owner: UserId) -> anyhow::Result<u32> {
        let count = lock(&self.emails)?.get(&owner).map_or(0, Vec::len);
        Ok(u32::try_from(count)?)
    }

    async fn find(&self, owner: UserId, id: EmailId) -> anyhow::Result<Option<StoredEmail>> {
        Ok(lock(&self.emails)?
            .get(&owner)
            .and_then(|stored| stored.iter().find(|s| s.email.id == id).cloned()))
    }

    async fn in_conversations_where(
        &self,
        owner: UserId,
        ids: &[EmailId],
        mark: Mark,
        on: bool,
    ) -> anyhow::Result<Vec<String>> {
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();
        let labels = lock(&self.labels)?;
        let threads = lock(&self.threads)?;
        // Which conversation a message is in, and in which part of it.
        let place = |stored: &StoredEmail| {
            let has = |label: &str| {
                labels
                    .get(&stored.provider_id)
                    .is_some_and(|kept| kept.iter().any(|l| l == label))
            };
            (
                threads.get(&stored.provider_id).cloned(),
                has("SPAM"),
                has("TRASH"),
            )
        };
        let named: Vec<_> = mine
            .iter()
            .filter(|stored| ids.contains(&stored.email.id))
            .map(place)
            .collect();

        Ok(mine
            .iter()
            .filter(|stored| {
                Self::carries(&labels, stored, mark) == on && named.contains(&place(stored))
            })
            .map(|stored| stored.provider_id.clone())
            .collect())
    }

    async fn provider_ids_where(
        &self,
        owner: UserId,
        ids: &[EmailId],
        mark: Mark,
        on: bool,
    ) -> anyhow::Result<Vec<String>> {
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();
        let labels = lock(&self.labels)?;

        Ok(mine
            .iter()
            .filter(|stored| ids.contains(&stored.email.id))
            .filter(|stored| Self::carries(&labels, stored, mark) == on)
            .map(|stored| stored.provider_id.clone())
            .collect())
    }

    async fn set_mark(
        &self,
        owner: UserId,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> anyhow::Result<()> {
        self.writable()?;
        let mut all = lock(&self.emails)?;
        let mut labels = lock(&self.labels)?;
        for stored in all.entry(owner).or_default() {
            if provider_ids.contains(&stored.provider_id) {
                if mark == Mark::Unread {
                    stored.email.unread = on;
                }
                let kept = labels.entry(stored.provider_id.clone()).or_default();
                kept.retain(|label| label != mark.label());
                if on {
                    kept.retain(|label| !mark.replaces().contains(&label.as_str()));
                    kept.push(mark.label().to_owned());
                }
            }
        }
        Ok(())
    }

    async fn stored_provider_ids(
        &self,
        owner: UserId,
        provider_ids: &[String],
    ) -> anyhow::Result<Vec<String>> {
        let all = lock(&self.emails)?;
        let mine = all.get(&owner).map(Vec::as_slice).unwrap_or_default();

        Ok(provider_ids
            .iter()
            .filter(|id| mine.iter().any(|stored| &stored.provider_id == *id))
            .cloned()
            .collect())
    }

    async fn insert_new(&self, owner: UserId, emails: &[FetchedEmail]) -> anyhow::Result<()> {
        self.store(owner, emails, false)
    }

    async fn upsert(&self, owner: UserId, emails: &[FetchedEmail]) -> anyhow::Result<()> {
        self.store(owner, emails, true)
    }

    async fn delete_by_provider_ids(
        &self,
        owner: UserId,
        provider_ids: &[String],
    ) -> anyhow::Result<()> {
        self.writable()?;
        if let Some(mine) = lock(&self.emails)?.get_mut(&owner) {
            mine.retain(|stored| !provider_ids.contains(&stored.provider_id));
        }
        Ok(())
    }

    async fn import_record(&self, owner: UserId) -> anyhow::Result<Option<ImportRecord>> {
        Ok(lock(&self.records)?.get(&owner).cloned())
    }

    async fn record_connected(&self, owner: UserId, at: DateTime<Utc>) -> anyhow::Result<()> {
        self.upsert_record(owner, at, |record| {
            record.status = if record.older_mail_complete {
                StoredImportStatus::Completed
            } else {
                StoredImportStatus::Running
            };
            record.started_at = at;
            record.progressed_at = at;
        })
    }

    async fn record_access_not_granted(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        self.upsert_record(owner, at, |record| {
            record.status = StoredImportStatus::AccessNotGranted;
            record.started_at = at;
        })
    }

    async fn start_from(
        &self,
        owner: UserId,
        position: &MailboxPosition,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        self.update(owner, |record| {
            record.history_id = Some(position.history_id.clone());
            record.inbox_total = position.inbox_total;
            record.page_token = None;
            record.older_mail_complete = false;
            record.finished_at = None;
            record.status = StoredImportStatus::Running;
            record.progressed_at = at;
        })
    }

    async fn save_history_id(
        &self,
        owner: UserId,
        history_id: &str,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        self.update(owner, |record| {
            record.history_id = Some(history_id.to_owned());
            record.progressed_at = at;
        })
    }

    async fn save_page_token(
        &self,
        owner: UserId,
        next_page_token: Option<&str>,
        at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        self.update(owner, |record| {
            record.page_token = next_page_token.map(str::to_owned);
            record.progressed_at = at;

            if next_page_token.is_none() {
                record.older_mail_complete = true;
                record.status = StoredImportStatus::Completed;
                record.finished_at = Some(at);
            }
        })
    }

    async fn restart_older_mail(&self, owner: UserId, at: DateTime<Utc>) -> anyhow::Result<()> {
        self.update(owner, |record| {
            record.page_token = None;
            record.progressed_at = at;
        })
    }

    async fn record_failed(&self, owner: UserId, at: DateTime<Utc>) -> anyhow::Result<()> {
        self.update(owner, |record| {
            record.status = StoredImportStatus::Failed;
            record.progressed_at = at;
        })
    }
}

/// Keeps mailbox keys the way the real store must: per owner, until they
/// expire.
#[derive(Clone, Default)]
struct FakeAccessStore {
    keys: Arc<Mutex<HashMap<UserId, MailAccess>>>,
}

impl MailAccessStore for FakeAccessStore {
    async fn put(&self, owner: UserId, access: MailAccess, now: DateTime<Utc>) {
        if let Ok(mut keys) = self.keys.lock() {
            keys.retain(|_, held| held.expires_at > now);
            keys.insert(owner, access);
        }
    }

    async fn get(&self, owner: UserId, now: DateTime<Utc>) -> Option<MailAccessToken> {
        let keys = self.keys.lock().ok()?;
        let access = keys.get(&owner)?;

        (access.expires_at > now).then(|| access.token.clone())
    }

    async fn connected_until(&self, owner: UserId, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let keys = self.keys.lock().ok()?;
        let access = keys.get(&owner)?;

        (access.expires_at > now).then_some(access.expires_at)
    }

    async fn remove(&self, owner: UserId) {
        if let Ok(mut keys) = self.keys.lock() {
            keys.remove(&owner);
        }
    }
}

/// What the fake image server answers every request with.
#[derive(Clone)]
enum ImageAnswer {
    /// These bytes.
    Bytes(Vec<u8>),
    /// The address is one that must not be contacted.
    Refused,
    /// More data than is allowed.
    TooLarge,
    /// No answer.
    Unreachable,
}

/// The smallest thing that passes for a PNG.
const A_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

/// Stands in for the senders' servers, and records every address asked for.
#[derive(Clone)]
struct FakeImages {
    answer: Arc<Mutex<ImageAnswer>>,
    fetched: Arc<Mutex<Vec<String>>>,
}

impl Default for FakeImages {
    fn default() -> Self {
        Self {
            answer: Arc::new(Mutex::new(ImageAnswer::Bytes(A_PNG.to_vec()))),
            fetched: Arc::default(),
        }
    }
}

impl FakeImages {
    fn now_answer(&self, answer: ImageAnswer) -> anyhow::Result<()> {
        *lock(&self.answer)? = answer;
        Ok(())
    }
}

impl ImageFetcher for FakeImages {
    async fn fetch(&self, url: &ImageUrl) -> Result<Vec<u8>, ImageError> {
        let unavailable = || ImageError::Unavailable(anyhow::anyhow!("test lock poisoned"));

        self.fetched
            .lock()
            .map_err(|_| unavailable())?
            .push(url.as_str().to_owned());

        match self.answer.lock().map_err(|_| unavailable())?.clone() {
            ImageAnswer::Bytes(bytes) => Ok(bytes),
            ImageAnswer::Refused => Err(ImageError::Refused("a private address".to_owned())),
            ImageAnswer::TooLarge => Err(ImageError::TooLarge),
            ImageAnswer::Unreachable => Err(ImageError::Unavailable(anyhow::anyhow!("no answer"))),
        }
    }
}

/// A clock the test moves by hand.
#[derive(Clone)]
struct FakeClock(Arc<Mutex<DateTime<Utc>>>);

impl FakeClock {
    fn at_start() -> Self {
        Self(Arc::new(Mutex::new(at(0))))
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

/// A fixed instant, `seconds` after the tests' start time.
fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + seconds, 0)
        .single()
        .expect("valid timestamp")
}

fn email(subject: &str, received_at: DateTime<Utc>) -> FetchedEmail {
    FetchedEmail {
        provider_id: format!("id-{subject}"),
        thread_id: format!("thread-{subject}"),
        sender: Sender {
            name: "Ada Lovelace".to_owned(),
            address: "ada@example.com".to_owned(),
        },
        subject: subject.to_owned(),
        snippet: format!("About {subject}"),
        received_at,
        unread: true,
        recipients: "me@example.com".to_owned(),
        labels: vec!["INBOX".to_owned(), "UNREAD".to_owned()],
    }
}

/// An email in `labels`' folders, read.
fn email_in(subject: &str, received_at: DateTime<Utc>, labels: &[&str]) -> FetchedEmail {
    FetchedEmail {
        unread: labels.contains(&"UNREAD"),
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        ..email(subject, received_at)
    }
}

/// `count` emails named `mail 0` (newest) to `mail <count - 1>` (oldest).
fn many_emails(count: i64) -> Vec<FetchedEmail> {
    (0..count)
        .map(|n| email(&format!("mail {n}"), at(-1 - n)))
        .collect()
}

fn a_user() -> UserId {
    UserId(Uuid::now_v7())
}

/// Mailbox access as Google grants it: good for an hour.
fn access() -> MailAccess {
    MailAccess {
        token: MailAccessToken::new("mail-access-token"),
        expires_at: at(3600),
    }
}

/// Access granted at a later sign-in, good for an hour from `now`.
fn access_from(now: DateTime<Utc>) -> MailAccess {
    MailAccess {
        token: MailAccessToken::new("mail-access-token"),
        expires_at: now + Duration::hours(1),
    }
}

fn outgoing() -> OutgoingEmail {
    OutgoingEmail::new("grace@example.com", "Lunch?", "Noon at the usual place.")
        .expect("valid message")
}

struct Harness {
    service: EmailServiceImpl<FakeProvider, FakeRepository, FakeAccessStore, FakeImages, FakeClock>,
    provider: FakeProvider,
    repository: FakeRepository,
    images: FakeImages,
    clock: FakeClock,
}

fn harness(answer: MailboxAnswer) -> Harness {
    let provider = FakeProvider::answering(answer);
    let repository = FakeRepository::default();
    let images = FakeImages::default();
    let clock = FakeClock::at_start();

    Harness {
        service: EmailServiceImpl::new(
            provider.clone(),
            repository.clone(),
            FakeAccessStore::default(),
            images.clone(),
            ImageLinks::new(MacKey::random().expect("a random key")),
            clock.clone(),
        ),
        provider,
        repository,
        images,
        clock,
    }
}

impl Harness {
    /// Connect and import everything, the way the sync driver does after
    /// sign-in: take the position, then copy older mail until it is done.
    async fn import(&self, owner: UserId) -> Result<(), EmailError> {
        self.service.connect_mailbox(owner, access()).await?;
        self.import_connected(owner).await
    }

    /// Import everything for a mailbox that is already connected.
    async fn import_connected(&self, owner: UserId) -> Result<(), EmailError> {
        self.service.import_new_mail(owner).await?;

        for _ in 0..100 {
            if self.service.import_older_mail(owner).await? != Backfill::More {
                return Ok(());
            }
        }

        Err(EmailError::Internal(anyhow::anyhow!(
            "the copy of older mail never finished"
        )))
    }

    async fn subjects(&self, owner: UserId) -> Result<Vec<String>, EmailError> {
        let inbox = self
            .service
            .inbox(owner, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?;
        Ok(inbox
            .conversations
            .into_iter()
            .map(|conversation| conversation.latest.subject)
            .collect())
    }

    /// The subjects in `folder`, newest first.
    async fn subjects_in(&self, owner: UserId, folder: Folder) -> Result<Vec<String>, EmailError> {
        let inbox = self
            .service
            .inbox(owner, folder, DEFAULT_LISTED_EMAILS)
            .await?;
        Ok(inbox
            .conversations
            .into_iter()
            .map(|conversation| conversation.latest.subject)
            .collect())
    }

    async fn status(&self, owner: UserId) -> Result<ImportStatus, EmailError> {
        Ok(self
            .service
            .inbox(owner, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .import)
    }

    /// The id of the owner's only stored email.
    async fn only_email_id(&self, owner: UserId) -> anyhow::Result<EmailId> {
        let inbox = self
            .service
            .inbox(owner, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?;
        inbox
            .conversations
            .first()
            .map(|conversation| conversation.latest.id)
            .ok_or_else(|| anyhow::anyhow!("no stored email"))
    }
}

// ---- Senders and outgoing messages -----------------------------------------

#[test]
fn a_from_header_with_a_name_gives_name_and_address() {
    let expected = Sender {
        name: "Ada Lovelace".to_owned(),
        address: "ada@example.com".to_owned(),
    };

    assert_eq!(Sender::parse("Ada Lovelace <ada@example.com>"), expected);
    assert_eq!(
        Sender::parse("\"Ada Lovelace\" <ada@example.com>"),
        expected
    );
    assert_eq!(
        Sender::parse("  Ada Lovelace  < ada@example.com >  "),
        expected
    );
}

#[test]
fn a_from_header_without_a_name_has_an_empty_name() {
    let expected = Sender {
        name: String::new(),
        address: "ada@example.com".to_owned(),
    };

    assert_eq!(Sender::parse("ada@example.com"), expected);
    assert_eq!(Sender::parse("<ada@example.com>"), expected);
}

#[test]
fn a_name_containing_a_bracket_keeps_the_last_address() {
    assert_eq!(
        Sender::parse("\"Ada <the first>\" <ada@example.com>"),
        Sender {
            name: "Ada <the first>".to_owned(),
            address: "ada@example.com".to_owned(),
        }
    );
}

#[test]
fn mail_access_tokens_are_never_printed() {
    assert_eq!(
        format!("{:?}", access()),
        "MailAccess { token: MailAccessToken(<redacted>), expires_at: 2027-01-15T09:00:00Z }"
    );
}

#[test]
fn an_outgoing_message_keeps_its_recipients_and_trims_the_subject() -> anyhow::Result<()> {
    let message = OutgoingEmail::new(
        " grace@example.com ,alan@example.co.uk, ",
        "  Lunch?  ",
        "Noon?\n",
    )?;

    assert_eq!(message.to(), ["grace@example.com", "alan@example.co.uk"]);
    assert_eq!(message.subject(), "Lunch?");
    assert_eq!(message.body(), "Noon?\n");
    Ok(())
}

#[test]
fn a_message_needs_a_recipient() {
    for to in ["", "  ", " , ,"] {
        assert!(matches!(
            OutgoingEmail::new(to, "Hi", "Hello"),
            Err(EmailError::NoRecipients)
        ));
    }
}

#[test]
fn recipients_must_be_plain_addresses() {
    for bad in [
        "grace",
        "grace@",
        "@example.com",
        "grace@example",
        "grace@.example.com",
        "grace@example.com.",
        "gr ace@example.com",
        "Grace <grace@example.com>",
        "grace@example.com;alan@example.com",
        "grace@@example.com",
        "\"grace\"@example.com",
        "grace\\@example.com",
    ] {
        let result = OutgoingEmail::new(bad, "Hi", "Hello");
        assert!(
            matches!(result, Err(EmailError::InvalidRecipient(_))),
            "accepted {bad:?}"
        );
    }
}

#[test]
fn a_recipient_cannot_smuggle_in_another_header() {
    let result = OutgoingEmail::new("grace@example.com\r\nBcc: eve@example.com", "Hi", "Hello");

    assert!(matches!(result, Err(EmailError::InvalidRecipient(_))));
}

#[test]
fn a_subject_cannot_smuggle_in_another_header() {
    for subject in [
        "Hi\r\nBcc: eve@example.com",
        "Hi\nthere",
        "Hi\tthere",
        "Hi\0",
    ] {
        let result = OutgoingEmail::new("grace@example.com", subject, "Hello");
        assert!(
            matches!(result, Err(EmailError::SubjectNotOneLine)),
            "accepted {subject:?}"
        );
    }
}

#[test]
fn the_limits_count_characters_and_are_enforced() {
    let many: Vec<String> = (0..=MAX_RECIPIENTS)
        .map(|i| format!("user{i}@example.com"))
        .collect();
    assert!(matches!(
        OutgoingEmail::new(&many.join(","), "Hi", "Hello"),
        Err(EmailError::TooManyRecipients)
    ));
    assert!(OutgoingEmail::new(&many[1..].join(","), "Hi", "Hello").is_ok());

    let longest_subject = "é".repeat(MAX_SUBJECT_CHARS);
    assert!(OutgoingEmail::new("grace@example.com", &longest_subject, "").is_ok());
    assert!(matches!(
        OutgoingEmail::new("grace@example.com", &format!("{longest_subject}é"), ""),
        Err(EmailError::SubjectTooLong)
    ));

    let too_long_body = "é".repeat(MAX_OUTGOING_BODY_CHARS + 1);
    assert!(matches!(
        OutgoingEmail::new("grace@example.com", "Hi", &too_long_body),
        Err(EmailError::BodyTooLong)
    ));
}

#[test]
fn a_message_with_neither_subject_nor_text_is_refused() {
    assert!(matches!(
        OutgoingEmail::new("grace@example.com", "  ", " \n "),
        Err(EmailError::EmptyMessage)
    ));
    assert!(OutgoingEmail::new("grace@example.com", "Just a subject", "").is_ok());
    assert!(OutgoingEmail::new("grace@example.com", "", "Just text").is_ok());
}

// ---- Importing --------------------------------------------------------------

#[tokio::test]
async fn someone_who_never_imported_has_an_empty_disconnected_inbox() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));

    let inbox = harness
        .service
        .inbox(a_user(), Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;

    assert_eq!(
        inbox,
        Inbox {
            mailbox_connected: false,
            import: ImportStatus::NeverRun,
            conversations: vec![],
            has_more: false,
        }
    );
    Ok(())
}

#[tokio::test]
async fn connecting_a_mailbox_starts_an_import_before_any_mail_arrives() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();

    harness.service.connect_mailbox(ada, access()).await?;

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert_eq!(
        inbox.import,
        ImportStatus::Running {
            stored: 0,
            inbox_total: None
        }
    );
    assert!(inbox.mailbox_connected);
    Ok(())
}

#[tokio::test]
async fn an_import_stores_the_inbox_newest_first_and_reports_the_count() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![
        email("older", at(-200)),
        email("newest", at(-10)),
        email("middle", at(-100)),
    ]));
    let ada = a_user();

    harness.service.connect_mailbox(ada, access()).await?;
    harness.clock.advance(Duration::seconds(3));
    harness.import_connected(ada).await?;

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert_eq!(
        inbox.import,
        ImportStatus::Completed {
            stored: 3,
            finished_at: at(3),
        }
    );
    assert_eq!(harness.subjects(ada).await?, ["newest", "middle", "older"]);

    let first = &inbox.conversations[0].latest;
    assert_eq!(first.sender.name, "Ada Lovelace");
    assert_eq!(first.snippet, "About newest");
    assert!(first.unread);
    Ok(())
}

#[tokio::test]
async fn the_position_is_taken_before_the_first_page_and_the_newest_page_comes_first()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(250)));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;

    // Copying older mail first still takes the position before any page.
    let step = harness.service.import_older_mail(ada).await?;

    assert_eq!(step, Backfill::More);
    assert_eq!(
        *lock(&harness.provider.calls)?,
        [
            "position with mail-access-token",
            "labels with mail-access-token",
            "page start 100 with mail-access-token",
            "lookup 100 with mail-access-token",
        ]
    );
    // The first page is the newest mail, already readable.
    assert_eq!(
        harness.subjects(ada).await?.first().map(String::as_str),
        Some("mail 0")
    );
    assert_eq!(
        harness.status(ada).await?,
        ImportStatus::Running {
            stored: 100,
            inbox_total: Some(250)
        }
    );
    Ok(())
}

#[tokio::test]
async fn older_mail_pauses_when_the_key_expires_and_resumes_at_the_next_sign_in()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(250)));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;
    harness.service.import_new_mail(ada).await?;
    harness.service.import_older_mail(ada).await?;

    // The hour is up.
    harness.clock.advance(Duration::hours(1));
    assert_eq!(
        harness.service.import_older_mail(ada).await?,
        Backfill::Disconnected
    );
    assert_eq!(
        harness.status(ada).await?,
        ImportStatus::Paused {
            stored: 100,
            inbox_total: Some(250)
        }
    );

    // Signing in again carries on from the second page, not the first.
    harness
        .service
        .connect_mailbox(ada, access_from(harness.clock.now()))
        .await?;
    assert_eq!(
        harness.service.import_older_mail(ada).await?,
        Backfill::More
    );
    assert_eq!(
        harness
            .provider
            .calls_matching("page")?
            .last()
            .map(String::as_str),
        Some("page p100 100 with mail-access-token")
    );

    assert_eq!(
        harness.service.import_older_mail(ada).await?,
        Backfill::Done
    );
    let inbox = harness.service.inbox(ada, Folder::Inbox, 1000).await?;
    assert_eq!(inbox.conversations.len(), 250);
    assert!(matches!(
        inbox.import,
        ImportStatus::Completed { stored: 250, .. }
    ));
    Ok(())
}

#[tokio::test]
async fn new_mail_reads_and_removals_reach_the_stored_emails() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![
        email("first", at(-20)),
        email("second", at(-10)),
    ]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.provider.deliver(email("brand new", at(5)))?;
    harness.provider.mark_read("id-second")?;
    harness.provider.take_out("id-first")?;
    assert_eq!(
        harness.service.import_new_mail(ada).await?,
        NewMail::Checked
    );

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    let summary: Vec<(&str, bool)> = inbox
        .conversations
        .iter()
        .map(|c| (c.latest.subject.as_str(), c.unread))
        .collect();
    assert_eq!(summary, [("brand new", true), ("second", false)]);

    // Only what changed was looked up, and the next check starts after it.
    assert_eq!(
        harness
            .provider
            .calls_matching("lookup")?
            .last()
            .map(String::as_str),
        Some("lookup 3 with mail-access-token")
    );
    harness.service.import_new_mail(ada).await?;
    assert_eq!(
        harness.provider.calls_matching("lookup")?.len(),
        2,
        "a check with no changes looks nothing up"
    );
    Ok(())
}

#[tokio::test]
async fn new_mail_that_arrives_while_older_mail_is_copied_is_not_lost() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(150)));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;
    harness.service.import_older_mail(ada).await?;

    harness.provider.deliver(email("during the copy", at(1)))?;
    harness.import_connected(ada).await?;

    assert_eq!(
        harness.subjects(ada).await?.first().map(String::as_str),
        Some("during the copy")
    );
    assert_eq!(harness.repository.count(ada).await?, 151);
    Ok(())
}

#[tokio::test]
async fn an_expired_change_log_restarts_the_copy_without_refetching_stored_mail()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(150)));
    let ada = a_user();
    harness.import(ada).await?;
    let lookups_before = harness.provider.calls_matching("lookup")?.len();

    harness.provider.forget_history()?;
    assert_eq!(
        harness.service.import_new_mail(ada).await?,
        NewMail::Checked
    );

    let record = harness.repository.record(ada)?;
    assert!(!record.older_mail_complete);
    assert_eq!(record.page_token, None);

    harness.import_connected(ada).await?;
    assert_eq!(
        harness.provider.calls_matching("lookup")?.len(),
        lookups_before,
        "every message was already stored"
    );
    assert!(matches!(
        harness.status(ada).await?,
        ImportStatus::Completed { stored: 150, .. }
    ));
    Ok(())
}

#[tokio::test]
async fn a_refused_page_token_restarts_the_copy_from_the_newest_page() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(150)));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;
    harness.service.import_older_mail(ada).await?;

    harness.provider.refuse_page_tokens(true)?;
    assert_eq!(
        harness.service.import_older_mail(ada).await?,
        Backfill::More
    );
    assert_eq!(harness.repository.record(ada)?.page_token, None);

    harness.provider.refuse_page_tokens(false)?;
    harness.import_connected(ada).await?;
    assert_eq!(harness.repository.count(ada).await?, 150);
    Ok(())
}

#[tokio::test]
async fn the_copy_does_not_overwrite_a_fresher_stored_message() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("news", at(-1))]));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;
    harness.service.import_new_mail(ada).await?;

    // The check for new mail stored the message as read...
    let mut read = email("news", at(-1));
    read.unread = false;
    harness.repository.upsert(ada, &[read]).await?;

    // ...and the copy of older mail, which read it earlier, leaves it be.
    let mut stale_lookup = email("news", at(-1));
    stale_lookup.unread = true;
    harness.repository.insert_new(ada, &[stale_lookup]).await?;

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(!inbox.conversations[0].unread);
    Ok(())
}

#[tokio::test]
async fn a_refused_key_stops_the_import_disconnects_and_keeps_the_stored_emails()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("kept", at(-100))]));
    let ada = a_user();
    harness.import(ada).await?;

    harness
        .provider
        .now_answers(MailboxAnswer::AccessRejected)?;

    assert_eq!(
        harness.service.import_new_mail(ada).await?,
        NewMail::Disconnected
    );
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(!inbox.mailbox_connected);
    assert_eq!(harness.subjects(ada).await?, ["kept"]);
    Ok(())
}

#[tokio::test]
async fn an_unreachable_provider_is_an_error_that_keeps_the_connection() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(150)));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;
    harness.service.import_older_mail(ada).await?;

    harness.provider.now_answers(MailboxAnswer::Unavailable)?;

    assert!(matches!(
        harness.service.import_older_mail(ada).await,
        Err(EmailError::MailUnavailable)
    ));
    assert!(matches!(
        harness.service.import_new_mail(ada).await,
        Err(EmailError::MailUnavailable)
    ));
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(inbox.mailbox_connected);
    assert_eq!(harness.repository.count(ada).await?, 100);
    Ok(())
}

#[tokio::test]
async fn a_storage_failure_is_reported_and_keeps_the_stored_emails() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("kept", at(-100))]));
    let ada = a_user();
    harness.import(ada).await?;
    harness.provider.deliver(email("unsaved", at(1)))?;

    harness
        .repository
        .storage_down
        .store(true, Ordering::SeqCst);

    assert!(matches!(
        harness.service.import_new_mail(ada).await,
        Err(EmailError::Internal(_))
    ));
    assert_eq!(harness.subjects(ada).await?, ["kept"]);
    Ok(())
}

#[tokio::test]
async fn an_import_that_stops_moving_is_shown_as_paused_after_five_minutes() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;

    harness
        .clock
        .advance(IMPORT_STALE_AFTER - Duration::seconds(1));
    assert!(matches!(
        harness.status(ada).await?,
        ImportStatus::Running { .. }
    ));

    harness.clock.advance(Duration::seconds(1));
    assert!(matches!(
        harness.status(ada).await?,
        ImportStatus::Paused { .. }
    ));
    Ok(())
}

#[tokio::test]
async fn a_failed_import_is_reported_with_what_was_stored() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("kept", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.service.record_import_failed(ada).await?;

    assert_eq!(
        harness.status(ada).await?,
        ImportStatus::Failed { stored: 1 }
    );
    Ok(())
}

#[tokio::test]
async fn reconnecting_after_a_complete_copy_reports_it_complete() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("done", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.clock.advance(Duration::hours(2));
    harness
        .service
        .connect_mailbox(ada, access_from(harness.clock.now()))
        .await?;

    assert!(matches!(
        harness.status(ada).await?,
        ImportStatus::Completed { stored: 1, .. }
    ));
    assert_eq!(
        harness.service.import_older_mail(ada).await?,
        Backfill::Done
    );
    Ok(())
}

#[tokio::test]
async fn signing_in_without_mail_access_is_recorded_and_ends_an_earlier_connection()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.service.record_access_not_granted(ada).await?;

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert_eq!(inbox.import, ImportStatus::AccessNotGranted);
    assert!(!inbox.mailbox_connected);
    Ok(())
}

#[tokio::test]
async fn the_inbox_lists_as_many_as_asked_and_says_whether_there_are_more() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(3)));
    let ada = a_user();
    harness.import(ada).await?;

    let two = harness.service.inbox(ada, Folder::Inbox, 2).await?;
    assert_eq!(two.conversations.len(), 2);
    assert!(two.has_more);

    let all = harness.service.inbox(ada, Folder::Inbox, 3).await?;
    assert_eq!(all.conversations.len(), 3);
    assert!(!all.has_more);

    // Zero is raised to one, and a huge limit is capped.
    assert_eq!(
        harness
            .service
            .inbox(ada, Folder::Inbox, 0)
            .await?
            .conversations
            .len(),
        1
    );
    assert_eq!(
        harness
            .service
            .inbox(ada, Folder::Inbox, u32::MAX)
            .await?
            .conversations
            .len(),
        3
    );
    Ok(())
}

#[tokio::test]
async fn each_person_has_their_own_inbox_and_import() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("ada's mail", at(-1))]));
    let ada = a_user();
    let grace = a_user();

    harness.import(ada).await?;

    assert_eq!(harness.subjects(ada).await?, ["ada's mail"]);
    assert_eq!(
        harness
            .service
            .inbox(grace, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?,
        Inbox {
            mailbox_connected: false,
            import: ImportStatus::NeverRun,
            conversations: vec![],
            has_more: false,
        }
    );
    // Grace's mailbox is not connected, so nothing is fetched for her.
    assert_eq!(
        harness.service.import_older_mail(grace).await?,
        Backfill::Disconnected
    );
    Ok(())
}

// ---- The mailbox connection --------------------------------------------------

#[tokio::test]
async fn a_mailbox_stays_connected_until_its_key_expires() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.clock.advance(Duration::seconds(3599));
    assert!(
        harness
            .service
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .mailbox_connected
    );

    harness.clock.advance(Duration::seconds(1));
    assert!(
        !harness
            .service
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .mailbox_connected
    );
    assert!(matches!(
        harness.service.send_email(ada, outgoing()).await,
        Err(EmailError::MailboxNotConnected)
    ));
    assert_eq!(
        harness.service.import_new_mail(ada).await?,
        NewMail::Disconnected
    );
    Ok(())
}

#[tokio::test]
async fn mailbox_access_says_until_when_and_how_the_import_stands() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("one", at(-1))]));
    let ada = a_user();

    let before = harness.service.mailbox_access(ada).await?;
    assert_eq!(before.connected_until, None);
    assert_eq!(before.import, ImportStatus::NeverRun);

    harness.import(ada).await?;
    let connected = harness.service.mailbox_access(ada).await?;
    assert_eq!(connected.connected_until, Some(at(3600)));
    assert!(matches!(
        connected.import,
        ImportStatus::Completed { stored: 1, .. }
    ));

    harness.service.disconnect_mailbox(ada).await;
    assert_eq!(
        harness.service.mailbox_access(ada).await?.connected_until,
        None
    );
    Ok(())
}

#[tokio::test]
async fn mailbox_access_says_when_gmail_was_not_allowed() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();

    harness.service.record_access_not_granted(ada).await?;

    let access = harness.service.mailbox_access(ada).await?;
    assert_eq!(access.connected_until, None);
    assert_eq!(access.import, ImportStatus::AccessNotGranted);
    Ok(())
}

#[tokio::test]
async fn signing_out_disconnects_the_mailbox_but_keeps_the_imported_mail() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("kept", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.service.disconnect_mailbox(ada).await;

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(!inbox.mailbox_connected);
    assert_eq!(harness.subjects(ada).await?, ["kept"]);
    Ok(())
}

// ---- Opening an email ---------------------------------------------------------

#[tokio::test]
async fn opening_an_email_fetches_its_text_with_the_owners_key() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    let opened = harness.service.open_email(ada, id).await?;

    assert_eq!(opened.email.subject, "report");
    assert_eq!(opened.to, "me@example.com");
    assert_eq!(opened.body, "Full text of id-report");
    assert!(opened.has_html);
    assert_eq!(
        lock(&harness.provider.calls)?.last().map(String::as_str),
        Some("open id-report with mail-access-token")
    );
    Ok(())
}

#[tokio::test]
async fn someone_elses_email_is_not_found_and_never_fetched() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("ada's", at(-1))]));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas_email = harness.only_email_id(ada).await?;
    let calls_before = lock(&harness.provider.calls)?.len();

    harness
        .provider
        .now_answers(MailboxAnswer::Emails(vec![]))?;
    let result = harness.service.open_email(grace, adas_email).await;

    assert!(matches!(result, Err(EmailError::NotFound)));
    assert_eq!(lock(&harness.provider.calls)?.len(), calls_before);
    Ok(())
}

#[tokio::test]
async fn opening_needs_a_connected_mailbox() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.service.disconnect_mailbox(ada).await;
    let result = harness.service.open_email(ada, id).await;

    assert!(matches!(result, Err(EmailError::MailboxNotConnected)));
    Ok(())
}

#[tokio::test]
async fn a_key_the_provider_refuses_disconnects_the_mailbox() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    // Revoked in the person's Google account, say.
    harness
        .provider
        .now_answers(MailboxAnswer::AccessRejected)?;
    let result = harness.service.open_email(ada, id).await;

    assert!(matches!(result, Err(EmailError::MailboxNotConnected)));
    assert!(
        !harness
            .service
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .mailbox_connected
    );
    Ok(())
}

#[tokio::test]
async fn an_email_deleted_from_the_mailbox_is_not_found() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.provider.now_answers(MailboxAnswer::NotFound)?;
    let result = harness.service.open_email(ada, id).await;

    assert!(matches!(result, Err(EmailError::NotFound)));
    // The mailbox itself is fine.
    assert!(
        harness
            .service
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .mailbox_connected
    );
    Ok(())
}

#[tokio::test]
async fn an_unreachable_provider_is_reported_as_such_and_stays_connected() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.provider.now_answers(MailboxAnswer::Unavailable)?;

    assert!(matches!(
        harness.service.open_email(ada, id).await,
        Err(EmailError::MailUnavailable)
    ));
    assert!(matches!(
        harness.service.send_email(ada, outgoing()).await,
        Err(EmailError::MailUnavailable)
    ));
    assert!(
        harness
            .service
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?
            .mailbox_connected
    );
    Ok(())
}

// ---- The HTML version ----------------------------------------------------------

#[tokio::test]
async fn a_plain_text_email_reports_no_html_and_has_none_to_serve() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("plain", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    let opened = harness.service.open_email(ada, id).await?;
    assert!(!opened.has_html);

    let result = harness.service.email_html(ada, id).await;
    assert!(matches!(result, Err(EmailError::NotFound)));
    Ok(())
}

#[tokio::test]
async fn the_html_version_is_sanitized_and_its_images_point_at_this_service() -> anyhow::Result<()>
{
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    let html = harness.service.email_html(ada, id).await?;

    assert!(html.as_str().contains("<b>HTML</b>"));
    assert!(!html.as_str().contains("script"));
    // The sender's server is not named anywhere the browser would go.
    assert!(!html.as_str().contains("tracker.example"));
    assert!(html.as_str().contains(r#"<img src="image?u="#));
    // Showing the document fetches nothing: images load when asked for.
    assert!(lock(&harness.images.fetched)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn the_html_version_has_the_same_guards_as_opening() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("ada's", at(-1))]));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas_email = harness.only_email_id(ada).await?;

    // Someone else's email is not found.
    let result = harness.service.email_html(grace, adas_email).await;
    assert!(matches!(result, Err(EmailError::NotFound)));

    // A disconnected mailbox cannot fetch it.
    harness.service.disconnect_mailbox(ada).await;
    let result = harness.service.email_html(ada, adas_email).await;
    assert!(matches!(result, Err(EmailError::MailboxNotConnected)));
    Ok(())
}

// ---- Images in the HTML version -------------------------------------------------

/// The `u` and `s` values of the one image reference in an email's HTML.
fn image_reference(html: &SafeHtml) -> anyhow::Result<(String, String)> {
    let reference = html
        .as_str()
        .split_once(r#"<img src="image?u="#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(reference, _)| reference)
        .ok_or_else(|| anyhow::anyhow!("no image reference in {}", html.as_str()))?;

    // The reference sits in an attribute, where `&` is written `&amp;`.
    let (encoded_url, signature) = reference
        .split_once("&amp;s=")
        .ok_or_else(|| anyhow::anyhow!("unexpected reference: {reference}"))?;

    Ok((encoded_url.to_owned(), signature.to_owned()))
}

/// A harness with one imported email, and the reference to its image.
async fn harness_with_an_image() -> anyhow::Result<(Harness, UserId, EmailId, String, String)> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    let html = harness.service.email_html(ada, id).await?;
    let (encoded_url, signature) = image_reference(&html)?;

    Ok((harness, ada, id, encoded_url, signature))
}

#[tokio::test]
async fn an_image_is_fetched_by_the_service_from_the_address_in_the_email() -> anyhow::Result<()> {
    let (harness, ada, id, encoded_url, signature) = harness_with_an_image().await?;

    let image = harness
        .service
        .email_image(ada, id, &encoded_url, &signature)
        .await?;

    assert_eq!(image.kind, ImageType::Png);
    assert_eq!(image.bytes, A_PNG);
    assert_eq!(
        *lock(&harness.images.fetched)?,
        ["https://tracker.example/open.gif"]
    );
    Ok(())
}

#[tokio::test]
async fn an_address_the_service_did_not_put_in_the_email_is_never_fetched() -> anyhow::Result<()> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    let (harness, ada, id, encoded_url, signature) = harness_with_an_image().await?;
    let grace = a_user();
    harness.import(grace).await?;
    let graces_email = harness.only_email_id(grace).await?;
    let internal = URL_SAFE_NO_PAD.encode("http://169.254.169.254/latest/meta-data/");

    let attempts = [
        // Another address under a real signature.
        harness
            .service
            .email_image(ada, id, &internal, &signature)
            .await,
        // No signature, and a made-up one.
        harness.service.email_image(ada, id, &encoded_url, "").await,
        harness
            .service
            .email_image(ada, id, &encoded_url, "AAAA")
            .await,
        // Ada's reference, presented by someone else.
        harness
            .service
            .email_image(grace, id, &encoded_url, &signature)
            .await,
        // Ada's reference, moved to another email.
        harness
            .service
            .email_image(ada, graces_email, &encoded_url, &signature)
            .await,
    ];

    for attempt in attempts {
        assert!(matches!(attempt, Err(EmailError::NotFound)), "{attempt:?}");
    }
    assert!(lock(&harness.images.fetched)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn only_real_image_data_is_passed_on() -> anyhow::Result<()> {
    let (harness, ada, id, encoded_url, signature) = harness_with_an_image().await?;

    for not_an_image in [
        &b"<!doctype html><script>alert(1)</script>"[..],
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>",
        b"{\"internal\": \"secret\"}",
        b"",
    ] {
        harness
            .images
            .now_answer(ImageAnswer::Bytes(not_an_image.to_vec()))?;

        let result = harness
            .service
            .email_image(ada, id, &encoded_url, &signature)
            .await;

        assert!(
            matches!(result, Err(EmailError::ImageUnavailable)),
            "{not_an_image:?} was passed on"
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_image_that_cannot_be_fetched_is_unavailable_whatever_the_reason() -> anyhow::Result<()>
{
    let (harness, ada, id, encoded_url, signature) = harness_with_an_image().await?;

    for answer in [
        ImageAnswer::Refused,
        ImageAnswer::TooLarge,
        ImageAnswer::Unreachable,
    ] {
        harness.images.now_answer(answer)?;

        let result = harness
            .service
            .email_image(ada, id, &encoded_url, &signature)
            .await;

        assert!(matches!(result, Err(EmailError::ImageUnavailable)));
    }
    Ok(())
}

#[tokio::test]
async fn an_image_needs_no_mailbox_connection_once_the_page_has_it() -> anyhow::Result<()> {
    let (harness, ada, id, encoded_url, signature) = harness_with_an_image().await?;

    // The key to the mailbox expires while the page is open.
    harness.clock.advance(Duration::hours(2));

    let image = harness
        .service
        .email_image(ada, id, &encoded_url, &signature)
        .await?;

    assert_eq!(image.kind, ImageType::Png);
    Ok(())
}

// ---- Sending -------------------------------------------------------------------

#[tokio::test]
async fn sending_hands_the_message_to_the_provider_with_the_owners_key() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.service.send_email(ada, outgoing()).await?;

    assert_eq!(*lock(&harness.provider.sent)?, [outgoing()]);
    assert_eq!(
        lock(&harness.provider.calls)?.last().map(String::as_str),
        Some("send with mail-access-token")
    );
    Ok(())
}

#[tokio::test]
async fn an_answer_is_sent_in_the_conversation_of_the_email_it_answers() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.service.send_answer(ada, id, outgoing()).await?;

    let sent = lock(&harness.provider.sent)?;
    assert_eq!(sent.len(), 1);
    let thread = sent[0]
        .thread()
        .ok_or_else(|| anyhow::anyhow!("the answer has no thread"))?;
    assert_eq!(thread.thread_id(), "18c2f0a1b2c3d4e5");
    assert_eq!(thread.in_reply_to(), Some("<id-report@mail.example>"));
    assert_eq!(
        thread.references(),
        ["<start@mail.example>", "<id-report@mail.example>"]
    );
    assert_eq!(sent[0].to(), outgoing().to());
    assert_eq!(
        lock(&harness.provider.calls)?.last().map(String::as_str),
        Some("send with mail-access-token")
    );
    Ok(())
}

#[tokio::test]
async fn answering_someone_elses_email_is_not_found_and_sends_nothing() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("ada's", at(-1))]));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas_email = harness.only_email_id(ada).await?;
    let calls_before = lock(&harness.provider.calls)?.len();

    let result = harness
        .service
        .send_answer(grace, adas_email, outgoing())
        .await;

    assert!(matches!(result, Err(EmailError::NotFound)));
    assert!(lock(&harness.provider.sent)?.is_empty());
    assert_eq!(lock(&harness.provider.calls)?.len(), calls_before);
    Ok(())
}

#[tokio::test]
async fn a_forward_carries_the_original_whole_in_its_conversation() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.service.send_forward(ada, id, outgoing()).await?;

    let sent = lock(&harness.provider.sent)?;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].body(), outgoing().body());
    let original = sent[0]
        .carried()
        .ok_or_else(|| anyhow::anyhow!("the forward carries no original"))?;
    assert_eq!(original.style, OriginalStyle::Forward);
    assert_eq!(original.subject, "report");
    assert_eq!(original.text, "Full text of id-report");
    assert!(
        original
            .html
            .as_deref()
            .is_some_and(|html| html.contains("<b>HTML</b>"))
    );

    let attachments = original.attachments();
    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0].content_id(), Some("logo@mail.example"));
    assert_eq!(attachments[1].content_type(), "application/pdf");
    // What the sender wrote is made safe to put in a header.
    assert_eq!(attachments[1].filename(), "reportBcc: x.pdf");
    assert_eq!(
        sent[0].thread().map(ReplyThread::thread_id),
        Some("18c2f0a1b2c3d4e5")
    );
    Ok(())
}

#[tokio::test]
async fn a_reply_quotes_the_original_with_its_pictures_but_not_its_attachments()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.service.send_reply(ada, id, outgoing()).await?;

    let sent = lock(&harness.provider.sent)?;
    assert_eq!(sent.len(), 1);
    let original = sent[0]
        .carried()
        .ok_or_else(|| anyhow::anyhow!("the reply quotes nothing"))?;
    assert_eq!(original.style, OriginalStyle::Quote);
    assert!(original.html.is_some());
    let attachments = original.attachments();
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].content_id(), Some("logo@mail.example"));
    assert_eq!(
        sent[0].thread().map(ReplyThread::thread_id),
        Some("18c2f0a1b2c3d4e5")
    );
    Ok(())
}

#[tokio::test]
async fn replying_to_someone_elses_email_is_not_found_and_sends_nothing() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("ada's", at(-1))]));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas_email = harness.only_email_id(ada).await?;

    let result = harness
        .service
        .send_reply(grace, adas_email, outgoing())
        .await;

    assert!(matches!(result, Err(EmailError::NotFound)));
    assert!(lock(&harness.provider.sent)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn forwarding_someone_elses_email_is_not_found_and_fetches_nothing() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("ada's", at(-1))]));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas_email = harness.only_email_id(ada).await?;
    let calls_before = lock(&harness.provider.calls)?.len();

    let result = harness
        .service
        .send_forward(grace, adas_email, outgoing())
        .await;

    assert!(matches!(result, Err(EmailError::NotFound)));
    assert!(lock(&harness.provider.sent)?.is_empty());
    assert_eq!(lock(&harness.provider.calls)?.len(), calls_before);
    Ok(())
}

#[tokio::test]
async fn a_forward_too_large_to_send_is_refused_and_nothing_is_sent() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("huge", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;

    let result = harness.service.send_forward(ada, id, outgoing()).await;

    assert!(matches!(result, Err(EmailError::ForwardTooLarge)));
    assert!(lock(&harness.provider.sent)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn answering_needs_a_connected_mailbox() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![email("report", at(-1))]));
    let ada = a_user();
    harness.import(ada).await?;
    let id = harness.only_email_id(ada).await?;
    harness.service.disconnect_mailbox(ada).await;

    let result = harness.service.send_answer(ada, id, outgoing()).await;

    assert!(matches!(result, Err(EmailError::MailboxNotConnected)));
    assert!(lock(&harness.provider.sent)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn sending_needs_a_connected_mailbox_and_sends_nothing_without_one() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));

    let result = harness.service.send_email(a_user(), outgoing()).await;

    assert!(matches!(result, Err(EmailError::MailboxNotConnected)));
    assert!(lock(&harness.provider.sent)?.is_empty());
    assert!(lock(&harness.provider.calls)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_message_the_provider_refuses_carries_its_reason() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ada = a_user();
    harness.import(ada).await?;

    harness.provider.now_answers(MailboxAnswer::Rejected)?;
    let result = harness.service.send_email(ada, outgoing()).await;

    let Err(EmailError::SendRejected(reason)) = result else {
        anyhow::bail!("expected a rejected send");
    };
    assert_eq!(reason, "Invalid To header");
    Ok(())
}

#[tokio::test]
async fn a_rate_limit_asks_to_wait_and_keeps_the_connection() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(many_emails(150)));
    let ada = a_user();
    harness.service.connect_mailbox(ada, access()).await?;
    harness.service.import_older_mail(ada).await?;
    let id = harness.only_email_id(ada).await?;

    harness.provider.now_answers(MailboxAnswer::RateLimited)?;

    assert!(matches!(
        harness.service.import_older_mail(ada).await,
        Err(EmailError::RateLimited)
    ));
    assert!(matches!(
        harness.service.import_new_mail(ada).await,
        Err(EmailError::RateLimited)
    ));
    assert!(matches!(
        harness.service.open_email(ada, id).await,
        Err(EmailError::RateLimited)
    ));

    // Nothing was lost and nothing was disconnected: the next page resumes.
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    assert!(inbox.mailbox_connected);
    assert_eq!(harness.repository.count(ada).await?, 100);

    harness
        .provider
        .now_answers(MailboxAnswer::Emails(many_emails(150)))?;
    harness.import_connected(ada).await?;
    assert_eq!(harness.repository.count(ada).await?, 150);
    Ok(())
}

// ---- Folders ---------------------------------------------------------------------

/// A mailbox with something in every kind of folder.
fn a_full_mailbox() -> Vec<FetchedEmail> {
    vec![
        email_in(
            "new mail",
            at(-1),
            &["INBOX", "UNREAD", "CATEGORY_PERSONAL"],
        ),
        email_in(
            "a sale",
            at(-2),
            &["INBOX", "UNREAD", "CATEGORY_PROMOTIONS"],
        ),
        email_in("my reply", at(-3), &["SENT"]),
        email_in("half written", at(-4), &["DRAFT"]),
        email_in("archived", at(-5), &["STARRED", "IMPORTANT"]),
        email_in("junk", at(-6), &["SPAM", "UNREAD"]),
        email_in("binned", at(-7), &["TRASH"]),
    ]
}

#[tokio::test]
async fn the_whole_mailbox_is_copied_and_each_folder_lists_its_own() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;

    let folder = |folder| harness.subjects_in(ada, folder);

    // The sale is under Promotions, not in Inbox, as in Gmail.
    assert_eq!(folder(Folder::Inbox).await?, ["new mail"]);
    assert_eq!(folder(Folder::Sent).await?, ["my reply"]);
    assert_eq!(folder(Folder::Drafts).await?, ["half written"]);
    assert_eq!(folder(Folder::Starred).await?, ["archived"]);
    assert_eq!(folder(Folder::Important).await?, ["archived"]);
    assert_eq!(folder(Folder::Spam).await?, ["junk"]);
    assert_eq!(folder(Folder::Trash).await?, ["binned"]);
    assert_eq!(folder(Folder::Promotions).await?, ["a sale"]);
    assert!(folder(Folder::Social).await?.is_empty());
    // All mail is everything but spam and trash, archived mail included.
    assert_eq!(
        folder(Folder::AllMail).await?,
        ["new mail", "a sale", "my reply", "half written", "archived"]
    );
    Ok(())
}

#[tokio::test]
async fn inbox_shows_updates_and_starred_or_important_mail_but_not_other_categories()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![
        email_in("primary", at(-1), &["INBOX", "CATEGORY_PERSONAL"]),
        email_in("an update", at(-2), &["INBOX", "CATEGORY_UPDATES"]),
        email_in(
            "starred sale",
            at(-3),
            &["INBOX", "STARRED", "CATEGORY_PROMOTIONS"],
        ),
        email_in(
            "important post",
            at(-4),
            &["INBOX", "IMPORTANT", "CATEGORY_FORUMS"],
        ),
        email_in("a sale", at(-5), &["INBOX", "CATEGORY_PROMOTIONS"]),
        email_in("a friend", at(-6), &["INBOX", "CATEGORY_SOCIAL"]),
        email_in(
            "archived",
            at(-7),
            &["STARRED", "IMPORTANT", "CATEGORY_UPDATES"],
        ),
    ]));
    let ada = a_user();
    harness.import(ada).await?;

    let folder = |folder| harness.subjects_in(ada, folder);

    // Only mail in the inbox: archived mail stays out, starred or not.
    assert_eq!(
        folder(Folder::Inbox).await?,
        ["primary", "an update", "starred sale", "important post"]
    );
    // Each folder on its own shows only its mail.
    assert_eq!(folder(Folder::Updates).await?, ["an update", "archived"]);
    assert_eq!(folder(Folder::Starred).await?, ["starred sale", "archived"]);
    assert_eq!(
        folder(Folder::Important).await?,
        ["important post", "archived"]
    );
    assert_eq!(
        folder(Folder::Promotions).await?,
        ["starred sale", "a sale"]
    );
    assert_eq!(folder(Folder::Social).await?, ["a friend"]);
    Ok(())
}

#[tokio::test]
async fn archiving_moves_mail_out_of_the_inbox_without_deleting_it() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;

    harness.provider.archive("id-new mail")?;
    harness.service.import_new_mail(ada).await?;

    assert!(harness.subjects_in(ada, Folder::Inbox).await?.is_empty());
    assert!(
        harness
            .subjects_in(ada, Folder::AllMail)
            .await?
            .contains(&"new mail".to_owned())
    );
    Ok(())
}

#[tokio::test]
async fn mail_deleted_for_good_leaves_every_folder() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;

    harness.provider.take_out("id-binned")?;
    harness.service.import_new_mail(ada).await?;

    assert!(harness.subjects_in(ada, Folder::Trash).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn the_menu_counts_each_folder_the_way_gmail_does() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;

    let folders = harness.service.folders(ada).await?;

    // Every folder, in menu order.
    assert_eq!(
        folders
            .iter()
            .map(|summary| summary.folder)
            .collect::<Vec<_>>(),
        Folder::ALL
    );
    let of = |folder| {
        folders
            .iter()
            .find(|summary| summary.folder == folder)
            .map(|summary| (summary.total, summary.unread))
    };
    assert_eq!(of(Folder::Inbox), Some((1, 1)));
    assert_eq!(of(Folder::Promotions), Some((1, 1)));
    assert_eq!(of(Folder::Spam), Some((1, 1)));
    assert_eq!(of(Folder::Drafts), Some((1, 0)));
    assert_eq!(of(Folder::AllMail), Some((5, 2)));
    assert_eq!(of(Folder::Forums), Some((0, 0)));

    // Someone else's mail counts for nothing.
    let grace = harness.service.folders(a_user()).await?;
    assert!(grace.iter().all(|summary| summary.total == 0));
    Ok(())
}

#[test]
fn folders_have_stable_names_and_filters() {
    for folder in Folder::ALL {
        assert_eq!(Folder::from_slug(folder.slug()), Some(folder));
    }
    assert_eq!(Folder::from_slug("Inbox"), None);
    assert_eq!(Folder::from_slug("label_123"), None);

    let labels = |labels: &[&str]| -> Vec<String> {
        labels.iter().map(|label| (*label).to_owned()).collect()
    };

    // Mail copied before folders existed was inbox mail.
    assert!(Folder::Inbox.contains(None));
    assert!(!Folder::Sent.contains(None));
    assert!(!Folder::AllMail.contains(None));

    assert!(Folder::AllMail.contains(Some(&labels(&["SENT"]))));
    assert!(!Folder::AllMail.contains(Some(&labels(&["INBOX", "SPAM"]))));
    assert!(!Folder::AllMail.contains(Some(&labels(&["TRASH"]))));
    assert!(Folder::Drafts.contains(Some(&labels(&["DRAFT"]))));

    assert_eq!(Folder::Inbox.count_shown(), FolderCount::Unread);
    assert_eq!(Folder::Drafts.count_shown(), FolderCount::Total);
    assert_eq!(Folder::Sent.count_shown(), FolderCount::None);
}

// ---- Labels the person made --------------------------------------------------------

fn receipts() -> UserLabel {
    UserLabel {
        id: "Label_12".to_owned(),
        name: "Receipts".to_owned(),
    }
}

fn travel() -> UserLabel {
    UserLabel {
        id: "Label_3".to_owned(),
        name: "travel/2027".to_owned(),
    }
}

#[tokio::test]
async fn labels_are_read_at_the_start_and_listed_by_name_with_counts() -> anyhow::Result<()> {
    let mut mailbox = a_full_mailbox();
    mailbox[0].labels.push("Label_12".to_owned());
    mailbox[4].labels.push("Label_12".to_owned());
    mailbox[2].labels.push("Label_3".to_owned());
    let harness = harness(MailboxAnswer::Emails(mailbox));
    lock(&harness.provider.mailbox)?.labels = vec![travel(), receipts()];
    let ada = a_user();
    harness.import(ada).await?;

    let labels = harness.service.labels(ada).await?;

    // By name, whatever case: Receipts before travel.
    assert_eq!(
        labels,
        [
            LabelSummary {
                label: receipts(),
                total: 2,
                unread: 1,
            },
            LabelSummary {
                label: travel(),
                total: 1,
                unread: 0,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_labels_mail_is_listed_like_a_folder() -> anyhow::Result<()> {
    let mut mailbox = a_full_mailbox();
    mailbox[0].labels.push("Label_12".to_owned());
    mailbox[4].labels.push("Label_12".to_owned());
    let harness = harness(MailboxAnswer::Emails(mailbox));
    lock(&harness.provider.mailbox)?.labels = vec![receipts()];
    let ada = a_user();
    harness.import(ada).await?;

    let listed = harness
        .service
        .label_mail(ada, "Label_12", DEFAULT_LISTED_EMAILS)
        .await?;

    let subjects: Vec<String> = listed
        .conversations
        .into_iter()
        .map(|c| c.latest.subject)
        .collect();
    assert_eq!(subjects, ["new mail", "archived"]);
    Ok(())
}

#[tokio::test]
async fn a_label_that_is_not_the_owners_is_not_found() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    lock(&harness.provider.mailbox)?.labels = vec![receipts()];
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;

    for (owner, label) in [
        (ada, "Label_99"),
        (ada, "INBOX"),
        (ada, "Label_"),
        (ada, "label_12"),
        (ada, "Label_12 OR 1=1"),
        // Ada's label, asked for by someone else.
        (grace, "Label_12"),
    ] {
        let result = harness
            .service
            .label_mail(owner, label, DEFAULT_LISTED_EMAILS)
            .await;
        assert!(matches!(result, Err(EmailError::NotFound)), "{label:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_label_made_later_appears_when_mail_is_put_under_it() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;
    assert!(harness.service.labels(ada).await?.is_empty());

    harness.provider.label("id-new mail", receipts())?;
    harness.service.import_new_mail(ada).await?;

    let labels = harness.service.labels(ada).await?;
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].label, receipts());
    assert_eq!(labels[0].total, 1);
    Ok(())
}

#[test]
fn only_gmails_label_ids_count_as_labels_the_person_made() {
    for id in ["Label_1", "Label_1234567890"] {
        assert!(is_user_label_id(id), "{id}");
        assert!(is_kept_label(id), "{id}");
    }
    for id in [
        "Label_", "label_1", "Label_1a", "Label_-1", "INBOX", "", "CHAT",
    ] {
        assert!(!is_user_label_id(id), "{id}");
    }
    assert!(is_kept_label("INBOX"));
    assert!(!is_kept_label("CHAT"));
    assert!(!is_kept_label("CATEGORY_RESERVATIONS"));
}

#[tokio::test]
async fn label_names_are_read_after_a_restart_and_every_so_often() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;
    let labels_calls = |harness: &Harness| -> anyhow::Result<usize> {
        Ok(lock(&harness.provider.calls)?
            .iter()
            .filter(|call| call.starts_with("labels"))
            .count())
    };
    let after_import = labels_calls(&harness)?;

    // A label made in Gmail with no mail under it yet, so nothing moves.
    lock(&harness.provider.mailbox)?.labels = vec![receipts()];

    // Within the interval, quiet checks do not ask again.
    harness.service.import_new_mail(ada).await?;
    assert_eq!(labels_calls(&harness)?, after_import);
    assert!(harness.service.labels(ada).await?.is_empty());

    // After it, they do, and the new label appears.
    harness.clock.advance(LABELS_REFRESH_EVERY);
    harness.service.import_new_mail(ada).await?;
    assert_eq!(labels_calls(&harness)?, after_import + 1);
    assert_eq!(harness.service.labels(ada).await?[0].label, receipts());
    Ok(())
}

#[tokio::test]
async fn the_first_check_after_a_restart_reads_label_names_with_nothing_changed()
-> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_full_mailbox()));
    let ada = a_user();
    harness.import(ada).await?;
    // Made in Gmail after the import took its position; no mail moves.
    lock(&harness.provider.mailbox)?.labels = vec![receipts()];

    // The process restarts: same storage and mailbox, nothing in memory.
    let restarted = EmailServiceImpl::new(
        harness.provider.clone(),
        harness.repository.clone(),
        FakeAccessStore::default(),
        FakeImages::default(),
        ImageLinks::new(MacKey::random()?),
        harness.clock.clone(),
    );
    restarted.connect_mailbox(ada, access()).await?;
    restarted.import_new_mail(ada).await?;

    assert_eq!(restarted.labels(ada).await?.len(), 1);
    Ok(())
}

// ---- Conversations ---------------------------------------------------------------

/// `email_in`, in conversation `thread`, from `sender`.
fn in_thread(
    subject: &str,
    received_at: DateTime<Utc>,
    labels: &[&str],
    thread: &str,
    sender: &str,
) -> FetchedEmail {
    FetchedEmail {
        thread_id: thread.to_owned(),
        sender: Sender {
            name: sender.to_owned(),
            address: format!("{}@example.com", sender.to_lowercase()),
        },
        ..email_in(subject, received_at, labels)
    }
}

/// Ada writes, Grace replies, Ada writes again; a spam reply too.
fn a_conversation() -> Vec<FetchedEmail> {
    vec![
        in_thread("Lunch?", at(-50), &["INBOX"], "t-lunch", "Ada"),
        in_thread("Re: Lunch?", at(-40), &["SENT"], "t-lunch", "Grace"),
        in_thread(
            "Re: Re: Lunch?",
            at(-30),
            &["INBOX", "UNREAD"],
            "t-lunch",
            "Ada",
        ),
        in_thread(
            "Re: Lunch? (spam)",
            at(-20),
            &["SPAM"],
            "t-lunch",
            "Mallory",
        ),
        in_thread("Other", at(-60), &["INBOX"], "t-other", "Ada"),
    ]
}

#[tokio::test]
async fn messages_in_one_conversation_are_listed_once() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    harness.import(ada).await?;

    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;

    assert_eq!(inbox.conversations.len(), 2);
    let lunch = &inbox.conversations[0];
    // Summed up by its newest message, and the spam reply left out.
    assert_eq!(lunch.latest.subject, "Re: Re: Lunch?");
    assert_eq!(lunch.latest.received_at, at(-30));
    assert_eq!(lunch.count, 3);
    assert!(lunch.unread);
    assert_eq!(lunch.senders, ["Ada", "Grace"]);
    assert_eq!(inbox.conversations[1].latest.subject, "Other");
    assert_eq!(inbox.conversations[1].count, 1);
    Ok(())
}

#[tokio::test]
async fn a_conversation_is_in_every_folder_one_of_its_messages_is_in() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    harness.import(ada).await?;

    // Sent holds Grace's reply, so the whole conversation is there.
    let sent = harness
        .service
        .inbox(ada, Folder::Sent, DEFAULT_LISTED_EMAILS)
        .await?;
    assert_eq!(sent.conversations.len(), 1);
    assert_eq!(sent.conversations[0].count, 3);

    // Spam shows the spam message alone.
    let spam = harness
        .service
        .inbox(ada, Folder::Spam, DEFAULT_LISTED_EMAILS)
        .await?;
    assert_eq!(spam.conversations.len(), 1);
    assert_eq!(spam.conversations[0].count, 1);
    assert_eq!(spam.conversations[0].latest.subject, "Re: Lunch? (spam)");
    Ok(())
}

#[tokio::test]
async fn folder_counts_count_conversations() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    harness.import(ada).await?;

    let folders = harness.service.folders(ada).await?;
    let inbox = folders
        .iter()
        .find(|summary| summary.folder == Folder::Inbox)
        .ok_or_else(|| anyhow::anyhow!("no inbox"))?;

    // Two conversations, one with an unread message.
    assert_eq!((inbox.total, inbox.unread), (2, 1));
    Ok(())
}

#[tokio::test]
async fn opening_a_conversation_shows_its_messages_oldest_first() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    harness.import(ada).await?;
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    let latest = inbox.conversations[0].latest.id;

    let thread = harness.service.thread(ada, latest).await?;

    let shown: Vec<(&str, DateTime<Utc>)> = thread
        .iter()
        .map(|message| (message.sender.name.as_str(), message.received_at))
        .collect();
    // No spam, opened from the inbox.
    assert_eq!(
        shown,
        [("Ada", at(-50)), ("Grace", at(-40)), ("Ada", at(-30))]
    );
    Ok(())
}

#[tokio::test]
async fn a_conversation_opened_from_spam_shows_its_spam() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    harness.import(ada).await?;
    let spam = harness
        .service
        .inbox(ada, Folder::Spam, DEFAULT_LISTED_EMAILS)
        .await?;

    let thread = harness
        .service
        .thread(ada, spam.conversations[0].latest.id)
        .await?;

    assert_eq!(thread.len(), 1);
    assert_eq!(thread[0].sender.name, "Mallory");
    Ok(())
}

#[tokio::test]
async fn someone_elses_conversation_is_not_found() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    let adas = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?
        .conversations[0]
        .latest
        .id;

    let result = harness.service.thread(grace, adas).await;

    assert!(matches!(result, Err(EmailError::NotFound)));
    Ok(())
}

#[test]
fn a_conversation_is_summed_up_by_its_newest_message() {
    let message = |name: &str, address: &str, seconds: i64, unread: bool| Email {
        id: EmailId(Uuid::now_v7()),
        sender: Sender {
            name: name.to_owned(),
            address: address.to_owned(),
        },
        subject: format!("from {address}"),
        snippet: String::new(),
        received_at: at(seconds),
        unread,
        recipients: String::new(),
    };

    let summary = Conversation::from_messages(vec![
        (
            message("Ada", "ada@example.com", -30, false),
            Some(vec!["INBOX".to_owned(), "STARRED".to_owned()]),
        ),
        (message("", "grace@example.com", -10, false), None),
        (message("Ada", "ada@example.com", -20, true), Some(vec![])),
    ]);

    let summary = summary.expect("a conversation");
    assert_eq!(summary.latest.subject, "from grace@example.com");
    assert_eq!(summary.count, 3);
    // One message of it is enough for either.
    assert!(summary.unread);
    assert!(summary.starred);
    // A sender with no name is shown by address; each sender once.
    assert_eq!(summary.senders, ["Ada", "grace@example.com"]);
    assert_eq!(Conversation::from_messages(vec![]), None);

    let plain = message("Ada", "ada@example.com", -30, false);
    let plain = Conversation::from_messages(vec![(plain, None)]).expect("a conversation");
    assert!(!plain.starred);
}

// ---- Marking as read ---------------------------------------------------------------

/// A conversation with two unread messages, and an unread one elsewhere.
fn unread_mail() -> Vec<FetchedEmail> {
    vec![
        in_thread("Lunch?", at(-50), &["INBOX", "UNREAD"], "t-lunch", "Ada"),
        in_thread(
            "Re: Lunch?",
            at(-40),
            &["INBOX", "UNREAD"],
            "t-lunch",
            "Ada",
        ),
        in_thread("Other", at(-60), &["INBOX", "UNREAD"], "t-other", "Ada"),
    ]
    .into_iter()
    .map(|email| FetchedEmail {
        unread: true,
        ..email
    })
    .collect()
}

/// The inbox's conversations, by newest subject, and whether each is unread.
async fn unread_in_inbox(
    service: &impl EmailService,
    owner: UserId,
) -> anyhow::Result<Vec<(String, bool)>> {
    Ok(service
        .inbox(owner, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?
        .conversations
        .into_iter()
        .map(|c| (c.latest.subject, c.unread))
        .collect())
}

/// The ids of the messages in the inbox's first conversation.
async fn first_conversation(
    service: &impl EmailService,
    owner: UserId,
) -> anyhow::Result<Vec<EmailId>> {
    let inbox = service
        .inbox(owner, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    let thread = service
        .thread(owner, inbox.conversations[0].latest.id)
        .await?;
    Ok(thread.into_iter().map(|email| email.id).collect())
}

#[tokio::test]
async fn marking_a_conversation_read_reads_all_of_it_and_nothing_else() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(unread_mail()));
    let ada = a_user();
    harness.import(ada).await?;
    let ids = first_conversation(&harness.service, ada).await?;
    assert_eq!(ids.len(), 2);

    harness.service.mark_read(ada, &ids).await?;

    let expected = [("Re: Lunch?".to_owned(), false), ("Other".to_owned(), true)];
    assert_eq!(unread_in_inbox(&harness.service, ada).await?, expected);
    // Gmail was told too, in one call, so the next check agrees.
    harness.service.import_new_mail(ada).await?;
    assert_eq!(unread_in_inbox(&harness.service, ada).await?, expected);
    assert_eq!(harness.provider.calls_matching("mark read 2")?.len(), 1);

    // Opened again, there is nothing to tell Gmail.
    harness.service.mark_read(ada, &ids).await?;
    assert_eq!(harness.provider.calls_matching("mark read")?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn mail_gmail_does_not_mark_stays_unread_here() -> anyhow::Result<()> {
    for (answer, refused_as) in [
        (MailboxAnswer::Unavailable, "Gmail could not be reached"),
        (MailboxAnswer::Rejected, "Gmail could not be reached"),
        (MailboxAnswer::RateLimited, "Gmail is busy"),
        (MailboxAnswer::AccessRejected, "connect Gmail"),
    ] {
        let harness = harness(MailboxAnswer::Emails(unread_mail()));
        let ada = a_user();
        harness.import(ada).await?;
        let ids = first_conversation(&harness.service, ada).await?;
        harness.provider.now_answers(answer)?;

        let refused = harness.service.mark_read(ada, &ids).await;

        let message = refused.err().map(|error| error.to_string());
        assert!(
            message.as_deref().unwrap_or("").starts_with(refused_as),
            "{message:?}"
        );
        assert!(unread_in_inbox(&harness.service, ada).await?[0].1);
    }
    Ok(())
}

#[tokio::test]
async fn no_one_marks_someone_elses_mail_read() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(unread_mail()));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas = first_conversation(&harness.service, ada).await?;

    // Answered like ids that do not exist, and Gmail is not asked.
    harness.service.mark_read(grace, &adas).await?;

    assert!(unread_in_inbox(&harness.service, ada).await?[0].1);
    assert!(harness.provider.calls_matching("mark read")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn too_many_emails_to_mark_read_are_refused() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(vec![]));
    let ids = vec![EmailId(Uuid::now_v7()); MAX_MARKED + 1];

    let ada = a_user();

    for refused in [
        harness.service.mark_read(ada, &ids).await,
        harness.service.mark_conversations_read(ada, &ids).await,
        harness.service.mark_unread(ada, &ids).await,
        harness.service.star(ada, &ids).await,
        harness.service.unstar_conversations(ada, &ids).await,
        harness.service.trash_conversations(ada, &ids).await,
    ] {
        assert!(matches!(refused, Err(EmailError::TooManyMarked)));
    }
    Ok(())
}

#[tokio::test]
async fn a_row_marked_read_and_unread_again_takes_its_conversation_along() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(unread_mail()));
    let ada = a_user();
    harness.import(ada).await?;
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    // All a list knows of a conversation: its newest message.
    let row = [inbox.conversations[0].latest.id];
    let state = |lunch| [("Re: Lunch?".to_owned(), lunch), ("Other".to_owned(), true)];

    harness.service.mark_conversations_read(ada, &row).await?;
    assert_eq!(unread_in_inbox(&harness.service, ada).await?, state(false));
    assert_eq!(harness.provider.calls_matching("mark read 2")?.len(), 1);

    harness.service.mark_unread(ada, &row).await?;
    assert_eq!(unread_in_inbox(&harness.service, ada).await?, state(true));
    assert_eq!(harness.provider.calls_matching("mark unread 1")?.len(), 1);

    // Gmail agrees at the next check, and there is nothing left to tell it.
    harness.service.import_new_mail(ada).await?;
    assert_eq!(unread_in_inbox(&harness.service, ada).await?, state(true));
    harness.service.mark_unread(ada, &row).await?;
    assert_eq!(harness.provider.calls_matching("mark unread")?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn no_one_marks_someone_elses_conversations() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(unread_mail()));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let adas = first_conversation(&harness.service, ada).await?;

    harness
        .service
        .mark_conversations_read(grace, &adas)
        .await?;
    assert!(unread_in_inbox(&harness.service, ada).await?[0].1);

    harness.service.mark_read(ada, &adas).await?;
    harness.service.mark_unread(grace, &adas).await?;
    harness.service.star(grace, &adas).await?;
    assert!(harness.provider.calls_matching("star")?.is_empty());
    harness.service.star(ada, &adas).await?;
    harness.service.unstar_conversations(grace, &adas).await?;
    assert!(harness.provider.calls_matching("unstar")?.is_empty());
    assert!(!unread_in_inbox(&harness.service, ada).await?[0].1);
    assert!(harness.provider.calls_matching("mark unread")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_row_is_starred_by_its_newest_message_and_unstarred_whole() -> anyhow::Result<()> {
    let mut mail = unread_mail();
    // The older message is starred already.
    mail[0].labels.push("STARRED".to_owned());
    let harness = harness(MailboxAnswer::Emails(mail));
    let ada = a_user();
    harness.import(ada).await?;
    let starred = async || -> anyhow::Result<Vec<bool>> {
        let inbox = harness
            .service
            .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
            .await?;
        Ok(inbox.conversations.iter().map(|c| c.starred).collect())
    };
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    let lunch = [inbox.conversations[0].latest.id];
    let other = [inbox.conversations[1].latest.id];
    assert_eq!(starred().await?, [true, false]);

    harness.service.star(ada, &other).await?;
    assert_eq!(starred().await?, [true, true]);
    assert_eq!(harness.provider.calls_matching("star 1")?.len(), 1);

    // The star is on a message the list does not name.
    harness.service.unstar_conversations(ada, &lunch).await?;
    assert_eq!(starred().await?, [false, true]);

    // Gmail agrees at the next check, and nothing else changed.
    harness.service.import_new_mail(ada).await?;
    assert_eq!(starred().await?, [false, true]);
    assert!(
        unread_in_inbox(&harness.service, ada)
            .await?
            .iter()
            .all(|(_, unread)| *unread)
    );

    // Nothing to change is nothing to tell Gmail.
    harness.service.star(ada, &other).await?;
    harness.service.unstar_conversations(ada, &lunch).await?;
    assert_eq!(harness.provider.calls_matching("star")?.len(), 1);
    assert_eq!(harness.provider.calls_matching("unstar")?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn deleting_a_row_moves_its_whole_conversation_to_trash() -> anyhow::Result<()> {
    let harness = harness(MailboxAnswer::Emails(a_conversation()));
    let ada = a_user();
    let grace = a_user();
    harness.import(ada).await?;
    harness.import(grace).await?;
    let subjects = async |folder| -> anyhow::Result<Vec<(String, u32)>> {
        let mail = harness
            .service
            .inbox(ada, folder, DEFAULT_LISTED_EMAILS)
            .await?;
        Ok(mail
            .conversations
            .into_iter()
            .map(|c| (c.latest.subject, c.count))
            .collect())
    };
    let inbox = harness
        .service
        .inbox(ada, Folder::Inbox, DEFAULT_LISTED_EMAILS)
        .await?;
    let lunch = [inbox.conversations[0].latest.id];

    // Someone else's is as absent as one that does not exist.
    harness.service.trash_conversations(grace, &lunch).await?;
    assert!(harness.provider.calls_matching("trash")?.is_empty());

    harness.service.trash_conversations(ada, &lunch).await?;

    let check = async || -> anyhow::Result<()> {
        assert_eq!(subjects(Folder::Inbox).await?, [("Other".to_owned(), 1)]);
        assert!(subjects(Folder::Sent).await?.is_empty());
        assert_eq!(
            subjects(Folder::Trash).await?,
            [("Re: Re: Lunch?".to_owned(), 3)]
        );
        // The spam reply was not shown with the rest, so it stays put.
        assert_eq!(
            subjects(Folder::Spam).await?,
            [("Re: Lunch? (spam)".to_owned(), 1)]
        );
        Ok(())
    };
    check().await?;
    assert_eq!(harness.provider.calls_matching("trash 3")?.len(), 1);

    // Gmail still has every message, and agrees at the next check.
    assert_eq!(lock(&harness.provider.mailbox)?.emails.len(), 5);
    harness.service.import_new_mail(ada).await?;
    check().await?;

    // In Trash already: nothing more happens to it.
    harness.service.trash_conversations(ada, &lunch).await?;
    assert_eq!(harness.provider.calls_matching("trash")?.len(), 1);
    Ok(())
}
