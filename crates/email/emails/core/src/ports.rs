//! Ports: the service inbound adapters drive, and what it requires.

use std::future::Future;

use chrono::{DateTime, Utc};
use user_id::UserId;

use crate::html::SafeHtml;
use crate::images::{Image, ImageError, ImageUrl};
use crate::models::{
    Backfill, Conversation, Email, EmailError, EmailId, FetchedEmail, Folder, FolderSummary,
    ImportRecord, Inbox, LabelSummary, LabelledEmail, MailAccess, MailAccessToken, MailError,
    MailboxAccess, MailboxChanges, MailboxPage, MailboxPosition, Mark, MessageContent,
    MessageLookup, MessagePart, NewMail, OpenedEmail, OutgoingEmail, StoredEmail, UserLabel,
};

/// The email use cases.
///
/// Every operation acts for one `owner`: a person sees only their own mail
/// and sends only from their own mailbox.
///
/// Importing is a sequence of small steps, so that whatever drives it can
/// interleave them, pause, and resume: [`import_new_mail`](Self::import_new_mail)
/// brings in what arrived since the last check, and
/// [`import_older_mail`](Self::import_older_mail) copies one more page of
/// older mail. Each step reads and saves its own position.
pub trait EmailService: Send + Sync + 'static {
    /// Up to `limit` of the owner's newest stored emails in `folder`, the
    /// state of their import, and whether their mailbox is connected.
    fn inbox(
        &self,
        owner: UserId,
        folder: Folder,
        limit: u32,
    ) -> impl Future<Output = Result<Inbox, EmailError>> + Send;

    /// Every folder the menu lists, in order, with how many of the owner's
    /// stored emails each holds and how many are unread.
    fn folders(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<Vec<FolderSummary>, EmailError>> + Send;

    /// The labels the owner made in Gmail, by name, with how many of their
    /// stored emails carry each and how many of those are unread.
    fn labels(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<Vec<LabelSummary>, EmailError>> + Send;

    /// Like [`inbox`](Self::inbox), for the emails that carry the label
    /// with id `label_id`. A label the owner does not have is
    /// [`EmailError::NotFound`].
    fn label_mail(
        &self,
        owner: UserId,
        label_id: &str,
        limit: u32,
    ) -> impl Future<Output = Result<Inbox, EmailError>> + Send;

    /// The owner signed in and granted `access`: connect their mailbox and
    /// mark the import as running (or complete, if older mail is already
    /// all copied). This is quick; call it before answering the sign-in.
    fn connect_mailbox(
        &self,
        owner: UserId,
        access: MailAccess,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// The owner signed in without granting mailbox access: disconnect any
    /// earlier connection and record why nothing is imported.
    fn record_access_not_granted(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// The owner signed out: forget the key to their mailbox.
    fn disconnect_mailbox(&self, owner: UserId) -> impl Future<Output = ()> + Send;

    /// Whether Gyre can reach the owner's mailbox right now and until when,
    /// with how the import stands: what the settings page shows.
    fn mailbox_access(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<MailboxAccess, EmailError>> + Send;

    /// Disconnect the owner's mailbox and withdraw Gyre's access at the
    /// provider, so their next sign-in asks again. `true` when it was
    /// withdrawn; `false` when Gyre held no working key to do it with (its
    /// keys last about an hour and live only in memory) or the provider
    /// refused. Either way the mailbox is disconnected.
    fn revoke_mailbox(&self, owner: UserId) -> impl Future<Output = bool> + Send;

    /// Bring the stored emails up to date with what changed in the mailbox
    /// since the last check: new mail, deletions, archiving, read state.
    /// The first call for a mailbox takes its position instead.
    fn import_new_mail(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<NewMail, EmailError>> + Send;

    /// Copy one more page of older inbox mail, resuming where the last page
    /// stopped. Messages already stored are not fetched again.
    fn import_older_mail(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<Backfill, EmailError>> + Send;

    /// Record that the import stopped on errors it could not get past. The
    /// next sign-in resumes it.
    fn record_import_failed(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Every message in the conversation the owner's email `id` belongs to,
    /// oldest first, as stored. Spam and trashed messages are left out
    /// unless `id` is itself in Spam or Trash. Another person's email is
    /// [`EmailError::NotFound`].
    fn thread(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> impl Future<Output = Result<Vec<Email>, EmailError>> + Send;

    /// Mark these emails of the owner's as read, at the mail provider and in
    /// storage: what opening a conversation does to the messages it shows.
    ///
    /// Emails already read are left alone, and so are ids that are not the
    /// owner's: they are as absent as ids that do not exist. Storage changes
    /// only once the provider has accepted, so the two never disagree.
    /// Refuses more than [`MAX_MARKED`](crate::models::MAX_MARKED) ids.
    fn mark_read(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Like [`mark_read`](Self::mark_read), for every message of the
    /// conversations these emails stand for in a list: those
    /// [`thread`](Self::thread) would show for each.
    fn mark_conversations_read(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// The reverse of [`mark_read`](Self::mark_read): mark these emails of
    /// the owner's as unread. One unread message makes its conversation
    /// unread, so naming the newest of each is enough.
    fn mark_unread(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Star these emails of the owner's, at the mail provider and in
    /// storage. One starred message makes its conversation starred, so
    /// naming the newest of each is enough. The rules of
    /// [`mark_read`](Self::mark_read) hold.
    fn star(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Take the star off every message of the conversations these emails
    /// stand for in a list, as
    /// [`mark_conversations_read`](Self::mark_conversations_read) reads them.
    fn unstar_conversations(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Move every message of the conversations these emails stand for in a
    /// list to Trash, at the mail provider and in storage. Nothing is
    /// deleted for good, and mail already in Trash stays as it is. The rules
    /// of [`mark_conversations_read`](Self::mark_conversations_read) hold.
    fn trash_conversations(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// One of the owner's emails with its full text, fetched from the mail
    /// provider now. The text is not stored.
    fn open_email(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> impl Future<Output = Result<OpenedEmail, EmailError>> + Send;

    /// The HTML version of one of the owner's emails, made safe to show,
    /// fetched from the mail provider now and not stored. Returns
    /// [`EmailError::NotFound`] when the email has no HTML version.
    ///
    /// Images on the sender's servers are replaced by references of the
    /// form `image?u=...&s=...`, relative to wherever the document is
    /// served. Serve `image` beside the document by passing those two
    /// values to [`email_image`](Self::email_image).
    fn email_html(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> impl Future<Output = Result<SafeHtml, EmailError>> + Send;

    /// An image one of the owner's emails refers to, fetched from the
    /// sender's server now, by this service, and not stored.
    ///
    /// `encoded_url` and `signature` are the `u` and `s` values of a
    /// reference [`email_html`](Self::email_html) put in that email's
    /// document. Any other pair is [`EmailError::NotFound`]: the service
    /// fetches only addresses it issued, for the person it issued them to.
    /// Returns [`EmailError::ImageUnavailable`] when the image cannot be
    /// fetched or is not an image.
    fn email_image(
        &self,
        owner: UserId,
        id: EmailId,
        encoded_url: &str,
        signature: &str,
    ) -> impl Future<Output = Result<Image, EmailError>> + Send;

    /// Send `email` from the owner's mailbox.
    fn send_email(
        &self,
        owner: UserId,
        email: OutgoingEmail,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Send `email` from the owner's mailbox as an answer (a reply or a
    /// forward) to their email `original`, in its conversation. Another
    /// person's email is [`EmailError::NotFound`], and nothing is sent.
    fn send_answer(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;
    /// Forward the owner's email `original` with `email` written above it,
    /// in its conversation: its text, its HTML version as the sender wrote
    /// it, and its pictures and attachments, fetched from the provider now.
    /// Another person's email is [`EmailError::NotFound`]; more than
    /// [`MAX_FORWARDED_BYTES`](crate::models::MAX_FORWARDED_BYTES) of
    /// pictures and attachments is [`EmailError::ForwardTooLarge`]. Nothing
    /// is sent in either case.
    fn send_forward(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;

    /// Reply to the owner's email `original` with `email`, in its
    /// conversation, quoting it below the text the way Gmail does: its
    /// text, its HTML version as the sender wrote it, and the pictures that
    /// HTML shows, fetched from the provider now. Its attachments are not
    /// sent again. Fails as [`send_forward`](Self::send_forward) does.
    fn send_reply(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> impl Future<Output = Result<(), EmailError>> + Send;
}

/// Outbound port: the person's mail provider (Gmail).
///
/// Only list fields are ever read for import: never bodies or attachments.
pub trait MailProvider: Send + Sync + 'static {
    /// Where the mailbox stands now: its change-log position and roughly
    /// how many messages the inbox holds.
    fn mailbox_position(
        &self,
        access: &MailAccessToken,
    ) -> impl Future<Output = Result<MailboxPosition, MailError>> + Send;

    /// One page of up to `size` message ids from the whole mailbox (every
    /// folder, spam and trash included), newest first, starting at
    /// `page_token` (or at the newest message when `None`). A token the
    /// provider no longer accepts is [`MailError::Rejected`].
    fn mailbox_page(
        &self,
        access: &MailAccessToken,
        page_token: Option<&str>,
        size: u32,
    ) -> impl Future<Output = Result<MailboxPage, MailError>> + Send;

    /// Every message that changed since `history_id`, and the position after
    /// them. [`MailError::HistoryExpired`] when the position is too old.
    fn changes_since(
        &self,
        access: &MailAccessToken,
        history_id: &str,
    ) -> impl Future<Output = Result<MailboxChanges, MailError>> + Send;

    /// The list fields of the messages with these ids, with the folders
    /// each is in now, and the ids of those that are deleted for good.
    fn mailbox_messages(
        &self,
        access: &MailAccessToken,
        ids: &[String],
    ) -> impl Future<Output = Result<MessageLookup, MailError>> + Send;

    /// The labels the person made, with their names, leaving out those Gmail
    /// is told to hide from its own label list. System labels are not
    /// included.
    fn labels(
        &self,
        access: &MailAccessToken,
    ) -> impl Future<Output = Result<Vec<UserLabel>, MailError>> + Send;

    /// The content of the message with this provider id: its plain text,
    /// and its HTML version untouched if it has one. Attachments are never
    /// fetched.
    fn message_content(
        &self,
        access: &MailAccessToken,
        provider_id: &str,
    ) -> impl Future<Output = Result<MessageContent, MailError>> + Send;

    /// The pictures and attachments of one message, with their bytes: every
    /// part except the text and HTML versions
    /// [`message_content`](Self::message_content) returns, or with
    /// `inline_only` just the parts shown inside the message. Refuses with
    /// [`MailError::TooLarge`], before fetching them, parts of more than
    /// `max_bytes` together.
    fn message_parts(
        &self,
        access: &MailAccessToken,
        provider_id: &str,
        max_bytes: usize,
        inline_only: bool,
    ) -> impl Future<Output = Result<Vec<MessagePart>, MailError>> + Send;

    /// Put `mark` on the messages with these provider ids, or with `on`
    /// false take it off, all in one call. Putting it on takes off what it
    /// [replaces](Mark::replaces). Takes at most
    /// [`MAX_MARKED`](crate::models::MAX_MARKED).
    fn set_mark(
        &self,
        access: &MailAccessToken,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> impl Future<Output = Result<(), MailError>> + Send;

    /// Send `email` from the mailbox `access` opens.
    fn send(
        &self,
        access: &MailAccessToken,
        email: &OutgoingEmail,
    ) -> impl Future<Output = Result<(), MailError>> + Send;

    /// Withdraw the permission `access` came from, at the provider: the
    /// app's access to the person's account ends, and their next sign-in
    /// asks for it again.
    fn revoke(
        &self,
        access: &MailAccessToken,
    ) -> impl Future<Output = Result<(), MailError>> + Send;
}

/// Outbound port: fetching an image from the server of whoever sent an
/// email.
///
/// The address comes from an email, so from a stranger, and the request is
/// made from inside Gyre's own network. An implementation must therefore:
///
/// - connect only to public internet addresses, checked against the
///   address it actually connects to, and again for every redirect;
/// - send nothing that identifies the reader: no cookies, no referrer, no
///   forwarded headers;
/// - stop reading at [`MAX_IMAGE_BYTES`](crate::images::MAX_IMAGE_BYTES),
///   and give up after a short time.
pub trait ImageFetcher: Send + Sync + 'static {
    /// What the server at `url` answers with, unexamined. The caller
    /// decides whether it is an image.
    fn fetch(&self, url: &ImageUrl) -> impl Future<Output = Result<Vec<u8>, ImageError>> + Send;
}

/// Outbound port: where the keys to connected mailboxes are held.
///
/// The implementation keeps them in memory only. Nothing here may write a
/// token anywhere it could outlive the process.
pub trait MailAccessStore: Send + Sync + 'static {
    /// Connect the owner's mailbox, replacing any earlier connection. `now`
    /// lets the store drop every key that has expired by then.
    fn put(
        &self,
        owner: UserId,
        access: MailAccess,
        now: DateTime<Utc>,
    ) -> impl Future<Output = ()> + Send;

    /// The key to the owner's mailbox, if it is connected and the key still
    /// works at `now`.
    fn get(
        &self,
        owner: UserId,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Option<MailAccessToken>> + Send;

    /// Until when the owner's mailbox key works, if it is connected and
    /// still works at `now`. Never the key itself.
    fn connected_until(
        &self,
        owner: UserId,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Option<DateTime<Utc>>> + Send;

    /// Disconnect the owner's mailbox. Does nothing if it is not connected.
    fn remove(&self, owner: UserId) -> impl Future<Output = ()> + Send;
}

/// Outbound port: where emails and import records are stored.
pub trait EmailRepository: Send + Sync + 'static {
    /// Up to `limit` of the owner's conversations in `folder`, the one with
    /// the newest message first. A conversation is in a folder when any of
    /// its messages is; it is summed up from the messages
    /// [`shown_in_conversation`](crate::models::shown_in_conversation) there.
    fn list(
        &self,
        owner: UserId,
        folder: Folder,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<Conversation>>> + Send;

    /// Every message in the conversation the owner's email `id` belongs to,
    /// oldest first, each with its labels (`None` for one copied before
    /// labels were kept). `None` when the owner has no such email.
    fn thread(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> impl Future<Output = anyhow::Result<Option<Vec<LabelledEmail>>>> + Send;

    /// How many of the owner's conversations each folder holds, and how
    /// many of those have an unread message, for every folder in
    /// [`Folder::ALL`].
    fn folder_summaries(
        &self,
        owner: UserId,
    ) -> impl Future<Output = anyhow::Result<Vec<FolderSummary>>> + Send;

    /// Like [`list`](Self::list), for the conversations with a message that
    /// carries the label with id `label_id`.
    fn list_label(
        &self,
        owner: UserId,
        label_id: &str,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<Conversation>>> + Send;

    /// Make the owner's labels exactly `labels`, replacing those stored.
    fn replace_labels(
        &self,
        owner: UserId,
        labels: &[UserLabel],
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// The owner's labels, with how many of their conversations carry each
    /// and how many of those have an unread message, in any order.
    fn label_summaries(
        &self,
        owner: UserId,
    ) -> impl Future<Output = anyhow::Result<Vec<LabelSummary>>> + Send;

    /// How many emails the owner has stored.
    fn count(&self, owner: UserId) -> impl Future<Output = anyhow::Result<u32>> + Send;

    /// The owner's email with this id, if they have one. An email that
    /// belongs to someone else is not found.
    fn find(
        &self,
        owner: UserId,
        id: EmailId,
    ) -> impl Future<Output = anyhow::Result<Option<StoredEmail>>> + Send;

    /// The provider ids of those of the owner's emails `ids` that carry
    /// `mark`, or with `on` false those that do not, in any order. Ids that
    /// are not the owner's are left out.
    fn provider_ids_where(
        &self,
        owner: UserId,
        ids: &[EmailId],
        mark: Mark,
        on: bool,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send;

    /// The provider ids of every message that carries `mark`, or with `on`
    /// false does not, in the conversations of the owner's emails `ids`, in
    /// any order, each once. A
    /// message counts only where it is shown with the email named: spam with
    /// spam, trashed with trashed, and the rest with the rest
    /// ([`shown_in_conversation`](crate::models::shown_in_conversation)).
    fn in_conversations_where(
        &self,
        owner: UserId,
        ids: &[EmailId],
        mark: Mark,
        on: bool,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send;

    /// Record that the owner's emails with these provider ids carry `mark`
    /// and not what it [replaces](Mark::replaces), or with `on` false that
    /// they do not carry it.
    fn set_mark(
        &self,
        owner: UserId,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Which of these provider ids the owner already has stored.
    fn stored_provider_ids(
        &self,
        owner: UserId,
        provider_ids: &[String],
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send;

    /// Store `emails`, leaving any the owner already has as they are.
    fn insert_new(
        &self,
        owner: UserId,
        emails: &[FetchedEmail],
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Store `emails`, replacing the stored fields of any the owner already
    /// has (a message's read state changes, for one).
    fn upsert(
        &self,
        owner: UserId,
        emails: &[FetchedEmail],
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Remove the owner's emails with these provider ids, if stored.
    fn delete_by_provider_ids(
        &self,
        owner: UserId,
        provider_ids: &[String],
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// The record of the owner's import, if there is one.
    fn import_record(
        &self,
        owner: UserId,
    ) -> impl Future<Output = anyhow::Result<Option<ImportRecord>>> + Send;

    /// Record that the owner connected their mailbox at `at`. The import is
    /// running again unless its copy of older mail is complete; its cursors
    /// are kept, so it resumes.
    fn record_connected(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Record that the owner signed in at `at` without granting access.
    /// The cursors are kept for when they grant it.
    fn record_access_not_granted(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Start the import over from `position`: new mail is counted from it,
    /// and the copy of older mail restarts from the newest message.
    fn start_from(
        &self,
        owner: UserId,
        position: &MailboxPosition,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Save the change-log position after a check for new mail.
    fn save_history_id(
        &self,
        owner: UserId,
        history_id: &str,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Save where the copy of older mail resumes. `None` means it is
    /// complete, which also marks the import completed.
    fn save_page_token(
        &self,
        owner: UserId,
        next_page_token: Option<&str>,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Restart the copy of older mail from the newest message, keeping
    /// everything stored. For a page token the provider stopped accepting.
    fn restart_older_mail(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Record that the import failed at `at`.
    fn record_failed(
        &self,
        owner: UserId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
}
