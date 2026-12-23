//! The emails HTTP API.
//!
//! - `GET /` returns the signed-in user's newest imported emails, the state
//!   of their import, and whether their mailbox is connected. Asking counts
//!   as looking at the inbox: while someone asks, new mail is fetched every
//!   few seconds (see [`crate::sync`]).
//! - `GET /access` says whether Gyre can reach their Gmail right now and
//!   until when, and how the import stands: what Settings shows.
//! - `GET /{id}` returns one of their emails with its full text, fetched
//!   from Gmail for this request.
//! - `GET /{id}/thread` returns every message in that email's
//!   conversation, as stored. Asking counts as looking too, so new
//!   messages in it are fetched while it is open.
//! - `GET /{id}/html` returns that email's HTML version as a sandboxed
//!   page for the web app to frame; see [`crate::html_document`].
//! - `GET /{id}/image` returns an image that page refers to, fetched from
//!   the sender's server by this service so the reader's browser never
//!   contacts it; see [`crate::image_response`].
//! - `POST /read` marks the emails it names as read, in Gmail and here: the
//!   web app sends it when a conversation is opened. With `conversations` it
//!   marks every message of their conversations: what the list's "Mark as
//!   read" does.
//! - `POST /unread` marks the emails it names as unread again.
//! - `POST /star` stars the emails it names, and `POST /unstar` takes the
//!   star off every message of their conversations.
//! - `POST /trash` moves their conversations to Trash. No route deletes mail
//!   for good.
//! - `POST /send` sends a message from their Gmail: a new one, or with
//!   `in_reply_to` a reply in one of their conversations; with `quote` too
//!   the reply quotes that email formatted, and with `forward` instead
//!   that email is forwarded whole, pictures and attachments included.
//!
//! Paths are relative to wherever the composition root nests this router;
//! the OpenAPI annotations below name the public `/emails` paths.
//!
//! Every route acts for the signed-in user. The composition root must wrap
//! this router in the auth middleware, which puts the caller's `UserId` in
//! the request extensions. Without it the `Extension<UserId>` extractor fails
//! every request with a 500, so a missing guard cannot expose or send mail.
//!
//! There is no route that connects a mailbox or starts an import: both
//! happen at sign-in, when the person grants access.

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use emails_core::{
    models::{
        Conversation, Email, EmailError, EmailId, Folder, FolderCount, FolderSummary, ImportStatus,
        Inbox, LabelSummary, MailboxAccess, OpenedEmail, OutgoingEmail,
    },
    ports::EmailService,
    service::DEFAULT_LISTED_EMAILS,
};
use model_error_response::ErrorResponse;
use serde::{Deserialize, Serialize};
use user_id::UserId;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    EmailApiError,
    html_document::{email_document, error_document},
    image_response::image_response,
    sync::MailSync,
};

#[cfg(test)]
mod test;

/// Shared state for the emails handlers.
pub struct EmailsRouterState<S> {
    service: Arc<S>,
    sync: MailSync<S>,
}

impl<S> Clone for EmailsRouterState<S> {
    fn clone(&self) -> Self {
        Self {
            service: Arc::clone(&self.service),
            sync: self.sync.clone(),
        }
    }
}

impl<S: EmailService> EmailsRouterState<S> {
    /// Build the state from an emails service and the driver of its
    /// imports. The composition root hands the same driver to whatever
    /// starts imports at sign-in.
    pub fn new(service: Arc<S>, sync: MailSync<S>) -> Self {
        Self { service, sync }
    }
}

/// Build the emails router. Nest it under `/emails`.
pub fn emails_router<S, T>(state: EmailsRouterState<S>) -> Router<T>
where
    S: EmailService,
    T: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/", get(get_inbox::<S>))
        .route("/folders", get(get_folders::<S>))
        .route("/labels", get(get_labels::<S>))
        .route("/access", get(get_mailbox_access::<S>))
        .route("/read", post(mark_emails_read::<S>))
        .route("/unread", post(mark_unread::<S>))
        .route("/star", post(star::<S>))
        .route("/unstar", post(unstar::<S>))
        .route("/trash", post(trash::<S>))
        .route("/send", post(send_email::<S>))
        .route("/{id}", get(get_email::<S>))
        .route("/{id}/thread", get(get_thread::<S>))
        .route("/{id}/html", get(get_email_html::<S>))
        .route("/{id}/image", get(get_email_image::<S>))
        .with_state(state)
}

/// An imported email as the API returns it.
#[derive(Debug, Serialize, ToSchema)]
pub struct EmailResponse {
    /// The email's id in Gyre.
    pub id: Uuid,
    /// The sender's display name; empty when the message gave only an address.
    pub sender_name: String,
    /// The sender's email address.
    pub sender_address: String,
    /// The subject line; empty when the message has none.
    pub subject: String,
    /// A short plain-text preview of the message.
    pub snippet: String,
    /// When the message was received.
    pub received_at: DateTime<Utc>,
    /// Whether the message was unread when it was imported.
    pub unread: bool,
    /// Who it was sent to, as its `To` header says; empty when unknown.
    /// Sent mail and drafts are listed by this rather than by the sender.
    pub recipients: String,
}

impl From<Email> for EmailResponse {
    fn from(email: Email) -> Self {
        Self {
            id: email.id.0,
            sender_name: email.sender.name,
            sender_address: email.sender.address,
            subject: email.subject,
            snippet: email.snippet,
            received_at: email.received_at,
            unread: email.unread,
            recipients: email.recipients,
        }
    }
}

/// Where the import stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportStatusResponse {
    /// Nothing has been imported for this person yet.
    NeverRun,
    /// The person signed in without granting access to their mailbox.
    AccessNotGranted,
    /// Older mail is being copied now; ask again shortly.
    Running,
    /// Older mail is partly copied and the copy is not running: the mailbox
    /// connection ended. Signing in again carries on.
    Paused,
    /// Every older message is copied. New mail keeps arriving while the
    /// mailbox is connected.
    Completed,
    /// The import stopped on errors. Signing in again carries on.
    Failed,
}

/// The state of the import.
#[derive(Debug, Serialize, ToSchema)]
pub struct ImportResponse {
    /// Where the import stands.
    pub status: ImportStatusResponse,
    /// How many emails are stored so far.
    pub stored_count: u32,
    /// Roughly how many messages the inbox holds, to show progress against.
    /// Present while older mail is being copied or paused, when Gmail says.
    pub inbox_total: Option<u32>,
    /// When the copy of older mail finished. Present when `status` is
    /// `completed`.
    pub finished_at: Option<DateTime<Utc>>,
}

impl From<ImportStatus> for ImportResponse {
    fn from(status: ImportStatus) -> Self {
        let response = |status, stored_count, inbox_total, finished_at| Self {
            status,
            stored_count,
            inbox_total,
            finished_at,
        };

        match status {
            ImportStatus::NeverRun => response(ImportStatusResponse::NeverRun, 0, None, None),
            ImportStatus::AccessNotGranted => {
                response(ImportStatusResponse::AccessNotGranted, 0, None, None)
            }
            ImportStatus::Running {
                stored,
                inbox_total,
            } => response(ImportStatusResponse::Running, stored, inbox_total, None),
            ImportStatus::Paused {
                stored,
                inbox_total,
            } => response(ImportStatusResponse::Paused, stored, inbox_total, None),
            ImportStatus::Completed {
                stored,
                finished_at,
            } => response(
                ImportStatusResponse::Completed,
                stored,
                None,
                Some(finished_at),
            ),
            ImportStatus::Failed { stored } => {
                response(ImportStatusResponse::Failed, stored, None, None)
            }
        }
    }
}

/// What the home page shows.
#[derive(Debug, Serialize, ToSchema)]
pub struct InboxResponse {
    /// Whether the mailbox is connected, which opening an email, sending
    /// one and fetching new mail need. It stays connected for about an hour
    /// after sign-in.
    pub mailbox_connected: bool,
    /// The state of the import.
    pub import: ImportResponse,
    /// The conversations with the newest mail, newest first.
    pub conversations: Vec<ConversationResponse>,
    /// Whether older conversations are stored than this holds; ask with a
    /// larger `limit` to see them.
    pub has_more: bool,
}

/// A conversation as a list shows it, summed up by its newest message.
#[derive(Debug, Serialize, ToSchema)]
pub struct ConversationResponse {
    /// The newest message shown. Its `id` is what opening the conversation
    /// asks for, at `/emails/{id}` and `/emails/{id}/thread`.
    pub latest: EmailResponse,
    /// How many messages the conversation shows.
    pub count: u32,
    /// Whether any of them is unread.
    pub unread: bool,
    /// Whether any of them is starred in Gmail.
    pub starred: bool,
    /// Who wrote its messages, oldest first, each once.
    pub senders: Vec<String>,
}

impl From<Conversation> for ConversationResponse {
    fn from(conversation: Conversation) -> Self {
        Self {
            latest: conversation.latest.into(),
            count: conversation.count,
            unread: conversation.unread,
            starred: conversation.starred,
            senders: conversation.senders,
        }
    }
}

/// The messages of one conversation, oldest first.
#[derive(Debug, Serialize, ToSchema)]
pub struct ThreadResponse {
    /// The messages, as lists show them; open one for its text.
    pub messages: Vec<EmailResponse>,
}

impl From<Inbox> for InboxResponse {
    fn from(inbox: Inbox) -> Self {
        Self {
            mailbox_connected: inbox.mailbox_connected,
            import: inbox.import.into(),
            conversations: inbox
                .conversations
                .into_iter()
                .map(ConversationResponse::from)
                .collect(),
            has_more: inbox.has_more,
        }
    }
}

/// Options for the inbox.
#[derive(Debug, Default, Deserialize)]
pub struct InboxQuery {
    /// Which folder to list: `inbox` when left out.
    folder: Option<String>,
    /// Which of the person's own labels to list, by id. Lists that label
    /// instead of a folder.
    label: Option<String>,
    /// How many of the newest emails to return: 100 when left out, at most
    /// 1000.
    limit: Option<u32>,
}

/// A Gmail folder the app lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FolderName {
    /// Mail in the inbox.
    Inbox,
    /// Starred mail.
    Starred,
    /// Mail marked important.
    Important,
    /// Sent mail.
    Sent,
    /// Unsent drafts.
    Drafts,
    /// Everything but spam and trash.
    AllMail,
    /// Spam.
    Spam,
    /// Trash.
    Trash,
    /// The Social category.
    Social,
    /// The Promotions category.
    Promotions,
    /// The Updates category.
    Updates,
    /// The Forums category.
    Forums,
}

impl From<Folder> for FolderName {
    fn from(folder: Folder) -> Self {
        match folder {
            Folder::Inbox => Self::Inbox,
            Folder::Starred => Self::Starred,
            Folder::Important => Self::Important,
            Folder::Sent => Self::Sent,
            Folder::Drafts => Self::Drafts,
            Folder::AllMail => Self::AllMail,
            Folder::Spam => Self::Spam,
            Folder::Trash => Self::Trash,
            Folder::Social => Self::Social,
            Folder::Promotions => Self::Promotions,
            Folder::Updates => Self::Updates,
            Folder::Forums => Self::Forums,
        }
    }
}

/// A label the person made in Gmail, as the menu lists it. Read only.
#[derive(Debug, Serialize, ToSchema)]
pub struct LabelResponse {
    /// Gmail's id for it; also its name in `GET /emails?label=`.
    pub id: String,
    /// Its name; nested labels are written `Parent/Child`.
    pub name: String,
    /// How many of its emails are unread, which Gmail shows beside it.
    pub unread: u32,
}

impl From<LabelSummary> for LabelResponse {
    fn from(summary: LabelSummary) -> Self {
        Self {
            id: summary.label.id,
            name: summary.label.name,
            unread: summary.unread,
        }
    }
}

/// One folder in the menu.
#[derive(Debug, Serialize, ToSchema)]
pub struct FolderResponse {
    /// Which folder; also its name in `GET /emails?folder=`.
    pub folder: FolderName,
    /// The number to show beside it, the way Gmail does: unread mail for
    /// most folders, every message for Drafts, and none for Starred, Sent,
    /// All mail and Trash.
    pub count: Option<u32>,
}

impl From<FolderSummary> for FolderResponse {
    fn from(summary: FolderSummary) -> Self {
        let count = match summary.folder.count_shown() {
            FolderCount::Unread => Some(summary.unread),
            FolderCount::Total => Some(summary.total),
            FolderCount::None => None,
        };

        Self {
            folder: summary.folder.into(),
            count,
        }
    }
}

/// An email opened for reading.
#[derive(Debug, Serialize, ToSchema)]
pub struct EmailDetailResponse {
    /// The email's id in Gyre.
    pub id: Uuid,
    /// The sender's display name; empty when the message gave only an address.
    pub sender_name: String,
    /// The sender's email address.
    pub sender_address: String,
    /// Who the message was addressed to, as its `To` header says.
    pub to: String,
    /// The subject line; empty when the message has none.
    pub subject: String,
    /// When the message was received.
    pub received_at: DateTime<Utc>,
    /// The message's text. Always plain text: show it as text, never as HTML.
    pub body: String,
    /// Whether the message also has an HTML version, served as a sandboxed
    /// page at `/emails/{id}/html`.
    pub has_html: bool,
}

impl From<OpenedEmail> for EmailDetailResponse {
    fn from(opened: OpenedEmail) -> Self {
        Self {
            id: opened.email.id.0,
            sender_name: opened.email.sender.name,
            sender_address: opened.email.sender.address,
            to: opened.to,
            subject: opened.email.subject,
            received_at: opened.email.received_at,
            body: opened.body,
            has_html: opened.has_html,
        }
    }
}

/// The body of a request to mark emails as read.
#[derive(Debug, Deserialize, ToSchema)]
pub struct MarkEmailsReadRequest {
    /// The ids of the emails to mark as read: at most 1000.
    pub ids: Vec<Uuid>,
    /// Mark every message in these emails' conversations, not only the
    /// emails themselves. Spam and trashed messages are left out unless the
    /// email is itself in Spam or Trash, as when the conversation is opened.
    #[serde(default)]
    pub conversations: bool,
}

/// The body of a mark-as-unread request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct MarkUnreadRequest {
    /// The ids of the emails to mark as unread: at most 1000.
    pub ids: Vec<Uuid>,
}

/// The body of a request to star emails, or to take the star off.
#[derive(Debug, Deserialize, ToSchema)]
pub struct StarRequest {
    /// The ids of the emails: at most 1000.
    pub ids: Vec<Uuid>,
}

/// The body of a request to move conversations to Trash.
#[derive(Debug, Deserialize, ToSchema)]
pub struct TrashRequest {
    /// The ids of emails in the conversations: at most 1000.
    pub ids: Vec<Uuid>,
}

/// The body of a send-email request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SendEmailRequest {
    /// One or more email addresses, separated by commas.
    pub to: String,
    /// The subject: a single line; may be empty if `body` is not.
    pub subject: String,
    /// The message text.
    pub body: String,
    /// The id of the signed-in user's email this message answers (a reply
    /// or a forward). Sent in that email's conversation. Omit for a new
    /// message.
    #[serde(default)]
    pub in_reply_to: Option<Uuid>,
    /// With `in_reply_to`: forward that email whole below `body`, its
    /// formatting, pictures and attachments included, as Gmail does.
    /// Without it, the request is refused.
    #[serde(default)]
    pub forward: bool,
    /// With `in_reply_to`: quote that email below `body`, its formatting and
    /// the pictures it shows included, as Gmail does in a reply. Its
    /// attachments are not sent again. Not with `forward`.
    #[serde(default)]
    pub quote: bool,
}

/// The signed-in user's newest imported emails and the state of their
/// import.
///
/// Asking keeps new mail coming: while someone asks every few seconds, the
/// server checks Gmail for new mail every few seconds.
#[utoipa::path(
    get,
    path = "/emails",
    tag = "emails",
    operation_id = "get_inbox",
    params(
        ("folder" = Option<String>, Query, description = "Which folder: inbox (when left out; Primary and Updates, plus starred and important inbox mail), starred, important, sent, drafts, all_mail, spam, trash, social, promotions, updates or forums"),
        ("label" = Option<String>, Query, description = "The id of one of the person's own labels, from GET /emails/labels, to list instead of a folder"),
        ("limit" = Option<u32>, Query, description = "How many of the newest emails to return: 100 when left out, at most 1000"),
    ),
    responses(
        (status = 200, description = "The user's newest imported emails in the folder, newest first", body = InboxResponse),
        (status = 400, description = "Malformed limit", body = ErrorResponse),
        (status = 404, description = "No such folder or label", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_inbox<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    query: Result<Query<InboxQuery>, QueryRejection>,
) -> Result<Json<InboxResponse>, EmailApiError> {
    let Query(query) = query?;

    state.sync.viewed(owner);

    let limit = query.limit.unwrap_or(DEFAULT_LISTED_EMAILS);

    let inbox = match (query.label.as_deref(), query.folder.as_deref()) {
        (Some(label), None) => state.service.label_mail(owner, label, limit).await?,
        // One list at a time.
        (Some(_), Some(_)) => return Err(EmailError::NotFound.into()),
        (None, folder) => {
            let folder = match folder {
                None => Folder::Inbox,
                Some(slug) => Folder::from_slug(slug).ok_or(EmailError::NotFound)?,
            };
            state.service.inbox(owner, folder, limit).await?
        }
    };

    Ok(Json(inbox.into()))
}

/// The labels the person made in Gmail, by name, with the number of unread
/// emails each holds. Read only: there is no way to make or change a label.
#[utoipa::path(
    get,
    path = "/emails/labels",
    tag = "emails",
    operation_id = "get_labels",
    responses(
        (status = 200, description = "The person's labels, by name", body = Vec<LabelResponse>),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_labels<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
) -> Result<Json<Vec<LabelResponse>>, EmailApiError> {
    let labels = state.service.labels(owner).await?;

    Ok(Json(labels.into_iter().map(LabelResponse::from).collect()))
}

/// Whether Gyre can reach the person's Gmail, as Settings shows it.
#[derive(Debug, Serialize, ToSchema)]
pub struct MailboxAccessResponse {
    /// Whether Gyre can read and send their mail right now.
    pub connected: bool,
    /// Until when: the end of the access Google gave at the last sign-in.
    /// Absent when not connected.
    pub connected_until: Option<DateTime<Utc>>,
    /// How the import of their mail stands.
    pub import: ImportResponse,
}

impl From<MailboxAccess> for MailboxAccessResponse {
    fn from(access: MailboxAccess) -> Self {
        Self {
            connected: access.connected_until.is_some(),
            connected_until: access.connected_until,
            import: access.import.into(),
        }
    }
}

/// Whether Gyre can reach the signed-in user's Gmail now and until when,
/// and how the import of their mail stands. Never the access itself.
#[utoipa::path(
    get,
    path = "/emails/access",
    tag = "emails",
    operation_id = "get_mailbox_access",
    responses(
        (status = 200, description = "The Gmail connection and the import", body = MailboxAccessResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_mailbox_access<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
) -> Result<Json<MailboxAccessResponse>, EmailApiError> {
    let access = state.service.mailbox_access(owner).await?;

    Ok(Json(access.into()))
}

/// The folders the menu lists, in order, with the count to show beside
/// each.
#[utoipa::path(
    get,
    path = "/emails/folders",
    tag = "emails",
    operation_id = "get_folders",
    responses(
        (status = 200, description = "Every folder, in menu order", body = Vec<FolderResponse>),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_folders<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
) -> Result<Json<Vec<FolderResponse>>, EmailApiError> {
    let folders = state.service.folders(owner).await?;

    Ok(Json(
        folders.into_iter().map(FolderResponse::from).collect(),
    ))
}

/// Every message in the conversation one of the signed-in user's emails
/// belongs to, oldest first, as stored: no text is fetched. Spam and
/// trashed messages are left out unless the email is itself in Spam or
/// Trash.
#[utoipa::path(
    get,
    path = "/emails/{id}/thread",
    tag = "emails",
    operation_id = "get_thread",
    params(("id" = Uuid, Path, description = "Id of any email in the conversation")),
    responses(
        (status = 200, description = "The conversation's messages, oldest first", body = ThreadResponse),
        (status = 400, description = "Malformed email id", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "The user has no email with this id", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_thread<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ThreadResponse>, EmailApiError> {
    let Path(id) = id?;

    // Reading a conversation is looking at one's mail too: keep checking
    // for new mail, so answers (one's own included) join it as they come.
    state.sync.viewed(owner);

    let messages = state.service.thread(owner, EmailId(id)).await?;

    Ok(Json(ThreadResponse {
        messages: messages.into_iter().map(EmailResponse::from).collect(),
    }))
}

/// One of the signed-in user's emails with its full text.
#[utoipa::path(
    get,
    path = "/emails/{id}",
    tag = "emails",
    operation_id = "get_email",
    params(("id" = Uuid, Path, description = "Id of the email to open")),
    responses(
        (status = 200, description = "The email with its text", body = EmailDetailResponse),
        (status = 400, description = "Malformed email id", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "The user has no email with this id, or it is gone from their mailbox", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn get_email<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<EmailDetailResponse>, EmailApiError> {
    let Path(id) = id?;

    let opened = state.service.open_email(owner, EmailId(id)).await?;

    Ok(Json(opened.into()))
}

/// The HTML version of one of the signed-in user's emails, as a page.
///
/// It is meant to be framed, not fetched: the response is a complete
/// document with its own sandbox and content security policy. Failures are
/// pages as well, because a frame shows whatever it is given.
///
/// Images on the sender's servers are rewritten to load from
/// `/emails/{id}/image`, so the reader's browser contacts only this API.
#[utoipa::path(
    get,
    path = "/emails/{id}/html",
    tag = "emails",
    operation_id = "get_email_html",
    params(("id" = Uuid, Path, description = "Id of the email")),
    responses(
        (status = 200, description = "The email's HTML version, sanitized, as a sandboxed page", body = String, content_type = "text/html"),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "No such email, or it has no HTML version", body = String, content_type = "text/html"),
        (status = 409, description = "The mailbox is not connected", body = String, content_type = "text/html"),
        (status = 502, description = "Gmail could not be reached", body = String, content_type = "text/html"),
        (status = 503, description = "Gmail's rate limit was reached", body = String, content_type = "text/html"),
    )
)]
pub async fn get_email_html<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Response {
    let Ok(Path(id)) = id else {
        return error_document(StatusCode::NOT_FOUND, "This message could not be found.");
    };

    match state.service.email_html(owner, EmailId(id)).await {
        Ok(html) => email_document(&html),
        Err(EmailError::NotFound) => {
            error_document(StatusCode::NOT_FOUND, "This message could not be found.")
        }
        Err(EmailError::MailboxNotConnected) => error_document(
            StatusCode::CONFLICT,
            "Gmail is not connected. Reconnect to see this message.",
        ),
        Err(EmailError::MailUnavailable) => error_document(
            StatusCode::BAD_GATEWAY,
            "Gmail could not be reached. Try again.",
        ),
        Err(EmailError::RateLimited) => error_document(
            StatusCode::SERVICE_UNAVAILABLE,
            "Gmail is busy. Try again in a minute.",
        ),
        Err(error) => {
            tracing::error!(?error, "could not serve an email's HTML version");
            error_document(
                StatusCode::INTERNAL_SERVER_ERROR,
                "This message could not be shown.",
            )
        }
    }
}

/// Which image of an email is asked for: the two values of a reference the
/// email's HTML page carries.
#[derive(Deserialize)]
pub struct EmailImageQuery {
    /// The image's address, as the page encoded it.
    u: String,
    /// The signature that shows this API wrote the reference.
    s: String,
}

/// An image that one of the signed-in user's emails refers to.
///
/// The API fetches it from the sender's server and passes it on, so the
/// sender never sees the reader's address, browser or cookies. Only the
/// references this API wrote into that user's copy of that email work;
/// they are not meant to be built by a client.
#[utoipa::path(
    get,
    path = "/emails/{id}/image",
    tag = "emails",
    operation_id = "get_email_image",
    params(
        ("id" = Uuid, Path, description = "Id of the email"),
        ("u" = String, Query, description = "The image's address, from a reference in the email's HTML page"),
        ("s" = String, Query, description = "The signature from the same reference"),
    ),
    responses(
        (status = 200, description = "The image: PNG, JPEG, GIF, WebP or AVIF", body = Vec<u8>, content_type = "image/*"),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "Not a reference this API wrote for this user and email", body = ErrorResponse),
        (status = 502, description = "The image could not be fetched, or is not an image", body = ErrorResponse),
    )
)]
pub async fn get_email_image<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EmailImageQuery>, QueryRejection>,
) -> Result<Response, EmailApiError> {
    // A reference that cannot be read is no reference: the same answer as
    // one that was never issued.
    let (Ok(Path(id)), Ok(Query(query))) = (id, query) else {
        return Err(EmailError::NotFound.into());
    };

    let image = state
        .service
        .email_image(owner, EmailId(id), &query.u, &query.s)
        .await?;

    Ok(image_response(image))
}

/// Mark the signed-in user's emails with these ids as read, in their Gmail
/// and here.
///
/// For an opened conversation the web app names the messages it shows, so
/// one that arrives meanwhile stays unread. For rows picked in a list, which
/// knows only each conversation's newest message, it sets `conversations`.
/// Ids that are not the user's emails are skipped without saying so.
#[utoipa::path(
    post,
    path = "/emails/read",
    tag = "emails",
    operation_id = "mark_emails_read",
    request_body = MarkEmailsReadRequest,
    responses(
        (status = 204, description = "Those of the emails that are the user's are read"),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 422, description = "A body of the wrong shape, or more than 1000 ids", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn mark_emails_read<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<MarkEmailsReadRequest>, JsonRejection>,
) -> Result<StatusCode, EmailApiError> {
    let Json(request) = request?;
    let ids: Vec<EmailId> = request.ids.into_iter().map(EmailId).collect();

    if request.conversations {
        state.service.mark_conversations_read(owner, &ids).await?;
    } else {
        state.service.mark_read(owner, &ids).await?;
    }

    Ok(StatusCode::NO_CONTENT)
}

/// Mark the signed-in user's emails with these ids as unread, in their Gmail
/// and here. One unread message makes its conversation unread. Ids that are
/// not the user's emails are skipped without saying so.
#[utoipa::path(
    post,
    path = "/emails/unread",
    tag = "emails",
    operation_id = "mark_unread",
    request_body = MarkUnreadRequest,
    responses(
        (status = 204, description = "Those of the emails that are the user's are unread"),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 422, description = "A body of the wrong shape, or more than 1000 ids", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn mark_unread<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<MarkUnreadRequest>, JsonRejection>,
) -> Result<StatusCode, EmailApiError> {
    let Json(request) = request?;
    let ids: Vec<EmailId> = request.ids.into_iter().map(EmailId).collect();

    state.service.mark_unread(owner, &ids).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Star the signed-in user's emails with these ids, in their Gmail and here.
/// One starred message makes its conversation starred. Ids that are not the
/// user's emails are skipped without saying so.
#[utoipa::path(
    post,
    path = "/emails/star",
    tag = "emails",
    operation_id = "star",
    request_body = StarRequest,
    responses(
        (status = 204, description = "Those of the emails that are the user's are starred"),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 422, description = "A body of the wrong shape, or more than 1000 ids", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn star<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<StarRequest>, JsonRejection>,
) -> Result<StatusCode, EmailApiError> {
    let Json(request) = request?;
    let ids: Vec<EmailId> = request.ids.into_iter().map(EmailId).collect();

    state.service.star(owner, &ids).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Take the star off every message in these emails' conversations, in the
/// signed-in user's Gmail and here: what is shown as one starred row stops
/// being starred. Ids that are not the user's emails are skipped without
/// saying so.
#[utoipa::path(
    post,
    path = "/emails/unstar",
    tag = "emails",
    operation_id = "unstar",
    request_body = StarRequest,
    responses(
        (status = 204, description = "No message in the conversations of the user's emails is starred"),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 422, description = "A body of the wrong shape, or more than 1000 ids", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn unstar<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<StarRequest>, JsonRejection>,
) -> Result<StatusCode, EmailApiError> {
    let Json(request) = request?;
    let ids: Vec<EmailId> = request.ids.into_iter().map(EmailId).collect();

    state.service.unstar_conversations(owner, &ids).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Move the conversations of these emails to Trash, in the signed-in user's
/// Gmail and here: every message shown in them. Nothing is deleted for good:
/// Gmail keeps mail in Trash for about 30 days, and it can be put back there.
/// Ids that are not the user's emails are skipped without saying so.
#[utoipa::path(
    post,
    path = "/emails/trash",
    tag = "emails",
    operation_id = "trash",
    request_body = TrashRequest,
    responses(
        (status = 204, description = "The conversations of the user's emails are in Trash"),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 422, description = "A body of the wrong shape, or more than 1000 ids", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn trash<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<TrashRequest>, JsonRejection>,
) -> Result<StatusCode, EmailApiError> {
    let Json(request) = request?;
    let ids: Vec<EmailId> = request.ids.into_iter().map(EmailId).collect();

    state.service.trash_conversations(owner, &ids).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Send a message from the signed-in user's Gmail: a new one, or, with
/// `in_reply_to`, a reply or forward in that email's conversation.
#[utoipa::path(
    post,
    path = "/emails/send",
    tag = "emails",
    operation_id = "send_email",
    request_body = SendEmailRequest,
    responses(
        (status = 204, description = "Gmail accepted the message"),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "`in_reply_to` names no email of the signed-in user's", body = ErrorResponse),
        (status = 409, description = "The mailbox is not connected; signing in again connects it", body = ErrorResponse),
        (status = 422, description = "Invalid recipients, subject or text; `forward` or `quote` without `in_reply_to`, or both; an original over 25 MB; or Gmail refused the message", body = ErrorResponse),
        (status = 502, description = "Gmail could not be reached", body = ErrorResponse),
        (status = 503, description = "Gmail's per-minute limit for this user is used up; try again in a minute", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn send_email<S: EmailService>(
    State(state): State<EmailsRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<SendEmailRequest>, JsonRejection>,
) -> Result<StatusCode, EmailApiError> {
    let Json(request) = request?;

    let email = OutgoingEmail::new(&request.to, &request.subject, &request.body)?;

    let refuse = |message: &str| EmailApiError::Malformed {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        message: message.to_owned(),
    };

    match (request.in_reply_to, request.forward, request.quote) {
        (_, true, true) => return Err(refuse("a message cannot both forward and quote")),
        (None, true, false) => {
            return Err(refuse("say which email to forward with in_reply_to"));
        }
        (None, false, true) => return Err(refuse("say which email to quote with in_reply_to")),
        (Some(original), true, false) => {
            state
                .service
                .send_forward(owner, EmailId(original), email)
                .await?;
        }
        (Some(original), false, true) => {
            state
                .service
                .send_reply(owner, EmailId(original), email)
                .await?;
        }
        (Some(original), false, false) => {
            state
                .service
                .send_answer(owner, EmailId(original), email)
                .await?;
        }
        (None, false, false) => state.service.send_email(owner, email).await?,
    }

    // What was sent is in the mailbox now: fetch it, so it shows in its
    // conversation and in Sent without waiting for the next look.
    state.sync.viewed(owner);

    Ok(StatusCode::NO_CONTENT)
}
