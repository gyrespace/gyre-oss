//! Emails, the import's state, and errors.

use std::fmt;

use chrono::{DateTime, Utc};
use uuid::Uuid;

#[cfg(test)]
mod test;

/// Identifies one stored email.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmailId(pub Uuid);

/// Who an email is from, as its `From` header says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sender {
    /// The display name; empty when the header has only an address.
    pub name: String,
    /// The email address.
    pub address: String,
}

impl Sender {
    /// Read a `From` header value.
    ///
    /// `"Ada Lovelace" <ada@example.com>` and `Ada Lovelace <ada@example.com>`
    /// give the name and the address; a bare `ada@example.com` gives an
    /// empty name. Anything else is kept whole as the address, so nothing the
    /// provider sent is dropped.
    pub fn parse(from_header: &str) -> Self {
        let header = from_header.trim();

        let bracketed = header
            .strip_suffix('>')
            .and_then(|rest| rest.rsplit_once('<'));

        match bracketed {
            Some((name, address)) => Self {
                name: name.trim().trim_matches('"').trim().to_owned(),
                address: address.trim().to_owned(),
            },
            None => Self {
                name: String::new(),
                address: header.to_owned(),
            },
        }
    }
}

/// An email as the mail provider reported it, not yet stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedEmail {
    /// The provider's id for the message.
    pub provider_id: String,
    /// The provider's id for the conversation the message belongs to.
    pub thread_id: String,
    /// Who the message is from.
    pub sender: Sender,
    /// The subject line; empty when the message has none.
    pub subject: String,
    /// A short plain-text preview of the message.
    pub snippet: String,
    /// When the provider received the message.
    pub received_at: DateTime<Utc>,
    /// Whether the person has not read it yet.
    pub unread: bool,
    /// Who it was sent to, as its `To` header says; empty when it has none.
    pub recipients: String,
    /// The folders and labels it is in: the provider's system labels in
    /// [`KEPT_LABELS`], and the ids of labels the person made (see
    /// [`is_user_label_id`]). Nothing else is kept.
    pub labels: Vec<String>,
}

/// The provider labels that are kept with an email: the system folders,
/// the inbox's category tabs, and whether it is unread. A folder is a
/// filter on these.
pub const KEPT_LABELS: [&str; 13] = [
    "INBOX",
    "SENT",
    "DRAFT",
    "STARRED",
    "IMPORTANT",
    "SPAM",
    "TRASH",
    "UNREAD",
    "CATEGORY_PERSONAL",
    "CATEGORY_SOCIAL",
    "CATEGORY_PROMOTIONS",
    "CATEGORY_UPDATES",
    "CATEGORY_FORUMS",
];

/// Whether `label` is the id of a label the person made in Gmail:
/// `Label_` and digits. Only the id travels with an email; the label's
/// name is kept apart ([`UserLabel`]), encrypted.
pub fn is_user_label_id(label: &str) -> bool {
    label
        .strip_prefix("Label_")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `label` is kept with an email: a system label in
/// [`KEPT_LABELS`] or the id of a label the person made.
pub fn is_kept_label(label: &str) -> bool {
    KEPT_LABELS.contains(&label) || is_user_label_id(label)
}

/// The categories Inbox leaves out. Inbox mail in one of these is shown
/// under its category, not in Inbox, unless it carries a label in
/// [`KEPT_IN_INBOX`]. Updates is not among them: Inbox shows it.
pub const LEFT_OUT_OF_INBOX: [&str; 3] =
    ["CATEGORY_SOCIAL", "CATEGORY_PROMOTIONS", "CATEGORY_FORUMS"];

/// Labels that keep inbox mail in Inbox whatever its category: starred
/// and important mail.
pub const KEPT_IN_INBOX: [&str; 2] = ["STARRED", "IMPORTANT"];

/// A label the person made in Gmail, as the folder menu lists it. Read
/// only: Gyre never creates, renames, applies or removes labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserLabel {
    /// Gmail's id for it, `Label_` and digits.
    pub id: String,
    /// Its name as the person wrote it. Nested labels are written
    /// `Parent/Child`.
    pub name: String,
}

/// A label in the menu and how many emails carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSummary {
    /// The label.
    pub label: UserLabel,
    /// How many stored emails carry it.
    pub total: u32,
    /// How many of those are unread.
    pub unread: u32,
}

/// A Gmail folder the app lists. Each is a filter on the labels stored with
/// an email ([`KEPT_LABELS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Folder {
    /// Mail in the inbox that is Primary or Updates, or starred, or
    /// important. Inbox mail sorted into Social, Promotions or Forums, and
    /// neither starred nor important, is shown under its category only.
    Inbox,
    /// Mail the person starred.
    Starred,
    /// Mail Gmail marked important.
    Important,
    /// Mail the person sent.
    Sent,
    /// Messages being written and not yet sent.
    Drafts,
    /// Everything except spam and trash, archived mail included.
    AllMail,
    /// Mail Gmail or the person marked as spam.
    Spam,
    /// Mail in the trash.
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

impl Folder {
    /// Every folder, in the order the menu lists them.
    pub const ALL: [Self; 12] = [
        Self::Inbox,
        Self::Starred,
        Self::Important,
        Self::Updates,
        Self::Sent,
        Self::Drafts,
        Self::AllMail,
        Self::Spam,
        Self::Trash,
        Self::Social,
        Self::Promotions,
        Self::Forums,
    ];

    /// The folder's name in addresses: `inbox`, `all_mail`, ...
    pub fn slug(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Starred => "starred",
            Self::Important => "important",
            Self::Sent => "sent",
            Self::Drafts => "drafts",
            Self::AllMail => "all_mail",
            Self::Spam => "spam",
            Self::Trash => "trash",
            Self::Social => "social",
            Self::Promotions => "promotions",
            Self::Updates => "updates",
            Self::Forums => "forums",
        }
    }

    /// The folder with this slug, if there is one.
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|folder| folder.slug() == slug)
    }

    /// The label an email in this folder carries. `None` for All mail,
    /// which is every email not in Spam or Trash.
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Inbox => Some("INBOX"),
            Self::Starred => Some("STARRED"),
            Self::Important => Some("IMPORTANT"),
            Self::Sent => Some("SENT"),
            Self::Drafts => Some("DRAFT"),
            Self::AllMail => None,
            Self::Spam => Some("SPAM"),
            Self::Trash => Some("TRASH"),
            Self::Social => Some("CATEGORY_SOCIAL"),
            Self::Promotions => Some("CATEGORY_PROMOTIONS"),
            Self::Updates => Some("CATEGORY_UPDATES"),
            Self::Forums => Some("CATEGORY_FORUMS"),
        }
    }

    /// Whether an email with `labels` is in this folder. `None` labels are
    /// an email copied before folders existed, which was an inbox email.
    pub fn contains(self, labels: Option<&[String]>) -> bool {
        let Some(labels) = labels else {
            return self == Self::Inbox;
        };
        let has = |label: &str| labels.iter().any(|kept| kept == label);

        match self {
            // Social, Promotions and Forums have their own folders, but
            // starred or important mail stays in Inbox too.
            Self::Inbox => {
                has("INBOX")
                    && (!LEFT_OUT_OF_INBOX.iter().any(|category| has(category))
                        || KEPT_IN_INBOX.iter().any(|label| has(label)))
            }
            Self::AllMail => !has("SPAM") && !has("TRASH"),
            _ => self.label().is_some_and(has),
        }
    }

    /// What the menu counts beside the folder, the way Gmail does: unread
    /// mail for most, every message for Drafts, nothing for the rest.
    pub fn count_shown(self) -> FolderCount {
        match self {
            Self::Inbox
            | Self::Important
            | Self::Spam
            | Self::Social
            | Self::Promotions
            | Self::Updates
            | Self::Forums => FolderCount::Unread,
            Self::Drafts => FolderCount::Total,
            Self::Starred | Self::Sent | Self::AllMail | Self::Trash => FolderCount::None,
        }
    }
}

/// Which number the folder menu shows beside a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderCount {
    /// How many of its emails are unread.
    Unread,
    /// How many emails it holds.
    Total,
    /// No number.
    None,
}

/// One folder in the menu and how many emails it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderSummary {
    /// The folder.
    pub folder: Folder,
    /// How many stored emails it holds.
    pub total: u32,
    /// How many of those are unread.
    pub unread: u32,
}

/// A stored email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    /// The email's id in Gyre.
    pub id: EmailId,
    /// Who the message is from.
    pub sender: Sender,
    /// The subject line; empty when the message has none.
    pub subject: String,
    /// A short plain-text preview of the message.
    pub snippet: String,
    /// When the provider received the message.
    pub received_at: DateTime<Utc>,
    /// Whether the person had not read it when it was imported.
    pub unread: bool,
    /// Who it was sent to; empty when unknown (copied before recipients
    /// were kept) or when it has no `To` header.
    pub recipients: String,
}

/// The key to one person's mailbox, granted at sign-in. It is kept in
/// memory only, for as long as the provider honours it, and never written
/// to storage or printed.
#[derive(Clone, PartialEq, Eq)]
pub struct MailAccessToken(String);

impl MailAccessToken {
    /// Wrap a token the person granted.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The token itself. Call this only where it is sent to the provider.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for MailAccessToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MailAccessToken(<redacted>)")
    }
}

/// A connection to one person's mailbox: the key and how long it works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailAccess {
    /// The key to the mailbox.
    pub token: MailAccessToken,
    /// When the provider stops accepting the token.
    pub expires_at: DateTime<Utc>,
}

/// A stored email together with what is needed to fetch the rest of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEmail {
    /// The email as lists show it.
    pub email: Email,
    /// The provider's id for the message.
    pub provider_id: String,
}

/// The parts of a message that are fetched only when it is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageContent {
    /// Who the message was addressed to, as its `To` header says.
    pub to: String,
    /// The message as plain text. A message that only has an HTML version
    /// arrives here already converted.
    pub text: String,
    /// The message's HTML version, exactly as the sender wrote it, when it
    /// has one. **Untrusted**: it must go through
    /// [`SafeHtml::sanitize`](crate::html::SafeHtml::sanitize) before it is
    /// shown to anyone.
    pub html: Option<String>,
    /// What an answer to the message needs to join its conversation.
    /// **Untrusted**: only [`ReplyThread::new`] may turn it into headers.
    pub thread: ThreadHeaders,
}

/// A message's place in its conversation, exactly as the provider and the
/// sender gave it. **Untrusted**: the `Message-ID` and `References` are
/// whatever the sender wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadHeaders {
    /// The provider's id for the conversation.
    pub thread_id: String,
    /// The message's `Message-ID` header; empty when it has none.
    pub message_id: String,
    /// The message's `References` header; empty when it has none.
    pub references: String,
}

/// An email opened for reading: the stored fields plus its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedEmail {
    /// The email as lists show it.
    pub email: Email,
    /// Who the message was addressed to.
    pub to: String,
    /// The message as plain text.
    pub body: String,
    /// Whether the message also has an HTML version, which
    /// [`EmailService::email_html`](crate::ports::EmailService::email_html)
    /// returns.
    pub has_html: bool,
}

/// Something a person can mark a message with. These, and those they
/// [replace](Self::replaces), are the only labels Gyre ever changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Not read yet.
    Unread,
    /// Starred.
    Starred,
    /// In Trash, where Gmail keeps mail about 30 days before deleting it.
    /// Gyre never deletes mail for good.
    Trashed,
}

impl Mark {
    /// The Gmail label that carries it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Unread => "UNREAD",
            Self::Starred => "STARRED",
            Self::Trashed => "TRASH",
        }
    }

    /// The labels that go when this mark is put on: trashed mail leaves the
    /// inbox, or Spam.
    pub fn replaces(self) -> &'static [&'static str] {
        match self {
            Self::Unread | Self::Starred => &[],
            Self::Trashed => &["INBOX", "SPAM"],
        }
    }
}

/// Most emails one request may mark as read, unread, starred or trashed:
/// what one Gmail call takes.
pub const MAX_MARKED: usize = 1000;

/// Most recipients one message may have.
pub const MAX_RECIPIENTS: usize = 20;

/// Longest accepted address, in characters (the limit email itself sets).
pub const MAX_ADDRESS_CHARS: usize = 254;

/// Longest accepted subject, in characters.
pub const MAX_SUBJECT_CHARS: usize = 300;

/// Longest accepted message text, in characters.
pub const MAX_OUTGOING_BODY_CHARS: usize = 100_000;

/// Whether `address` is a bare email address: `name@example.com`.
///
/// Deliberately strict. Anything with spaces, brackets, quotes or control
/// characters is refused, which keeps display names out and, with them,
/// every way of smuggling a second header into the message.
fn is_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };

    let plain = |c: char| !c.is_whitespace() && !c.is_control() && !"<>()[],;:\\\"@".contains(c);

    !local.is_empty()
        && address.chars().count() <= MAX_ADDRESS_CHARS
        && local.chars().all(plain)
        && domain.chars().all(plain)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

/// Longest accepted message id, in characters, angle brackets included.
pub const MAX_MESSAGE_ID_CHARS: usize = 250;

/// How many earlier message ids an answer's `References` header carries at
/// most: the newest ones, as RFC 5322 suggests when trimming.
pub const MAX_REFERENCES: usize = 20;

/// Whether `id` is a plain message id: `<` and `>` around visible ASCII
/// with no brackets, spaces or control characters in between. Anything
/// else is dropped, so a sender's header can never carry a line break or a
/// second header into an answer.
fn is_message_id(id: &str) -> bool {
    let Some(inner) = id.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) else {
        return false;
    };

    !inner.is_empty()
        && id.len() <= MAX_MESSAGE_ID_CHARS
        && inner
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'<' && byte != b'>')
}

/// Whether `id` looks like a provider's conversation id: letters and digits
/// only (Gmail's are hexadecimal).
fn is_thread_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The conversation an answer (a reply or a forward) joins: the provider's
/// thread, and the `In-Reply-To` and `References` headers that tie it to
/// the message it answers.
///
/// The only way to build one is [`ReplyThread::new`], so holding one proves
/// every id in it is a single, plain token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyThread {
    thread_id: String,
    in_reply_to: Option<String>,
    references: Vec<String>,
}

impl ReplyThread {
    /// Take what is safe from the answered message's headers. `None` when
    /// the conversation id is not a plain id, so the answer goes out on its
    /// own instead of carrying something unexpected. A malformed
    /// `Message-ID` or reference is dropped, not repaired.
    pub fn new(headers: &ThreadHeaders) -> Option<Self> {
        let thread_id = headers.thread_id.trim();

        if !is_thread_id(thread_id) {
            return None;
        }

        let in_reply_to = Some(headers.message_id.trim()).filter(|id| is_message_id(id));

        let mut references: Vec<String> = headers
            .references
            .split_whitespace()
            .filter(|id| is_message_id(id))
            .map(str::to_owned)
            .collect();

        if let Some(id) = in_reply_to {
            references.retain(|known| known != id);
            references.push(id.to_owned());
        }

        // The first reference names the conversation's start; keep it and
        // the newest ones.
        if references.len() > MAX_REFERENCES {
            let newest = references.split_off(references.len() - (MAX_REFERENCES - 1));
            references.truncate(1);
            references.extend(newest);
        }

        Some(Self {
            thread_id: thread_id.to_owned(),
            in_reply_to: in_reply_to.map(str::to_owned),
            references,
        })
    }

    /// The provider's id for the conversation.
    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    /// The answered message's id, for `In-Reply-To`.
    pub fn in_reply_to(&self) -> Option<&str> {
        self.in_reply_to.as_deref()
    }

    /// The conversation's message ids, oldest first, for `References`.
    pub fn references(&self) -> &[String] {
        &self.references
    }
}

/// Most bytes of pictures and attachments one forward carries, as Gmail
/// allows when sending: 25 MB.
pub const MAX_FORWARDED_BYTES: usize = 25 * 1024 * 1024;

/// Longest file name an attachment keeps, in characters.
pub const MAX_FILENAME_CHARS: usize = 200;

/// A picture or file inside a message, exactly as the provider gave it.
/// **Untrusted**: every field is what the sender wrote. Only
/// [`Attachment::new`] may turn it into part of an outgoing message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagePart {
    /// Its `Content-Type`, such as `image/png`.
    pub mime_type: String,
    /// Its file name; empty when it has none.
    pub filename: String,
    /// Its `Content-ID` header, which the message's HTML refers to as
    /// `cid:`; empty when it has none.
    pub content_id: String,
    /// Whether it is shown inside the message rather than offered as a
    /// file.
    pub inline: bool,
    /// Its bytes.
    pub data: Vec<u8>,
}

/// Whether `mime_type` is a plain `type/subtype` of token characters.
fn is_mime_type(mime_type: &str) -> bool {
    let token = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&byte))
    };

    mime_type
        .split_once('/')
        .is_some_and(|(kind, subtype)| token(kind) && token(subtype))
}

/// A picture or file a forward carries, made safe to name in the headers
/// of an outgoing message.
///
/// The only way to build one is [`Attachment::new`], so holding one proves
/// its type is a plain `type/subtype`, its file name has no line breaks or
/// quotes, and its content id is a single plain token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    content_type: String,
    filename: String,
    content_id: Option<String>,
    data: Vec<u8>,
}

impl Attachment {
    /// Keep what is safe of `part`. A type that is not plain becomes
    /// `application/octet-stream`; a file name loses control characters,
    /// quotes, backslashes and slashes; a content id that is not a plain
    /// id is dropped, and the part is then attached rather than shown
    /// inline.
    pub fn new(part: MessagePart) -> Self {
        let mime_type = part
            .mime_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let content_type = if is_mime_type(&mime_type) {
            mime_type
        } else {
            "application/octet-stream".to_owned()
        };

        let cleaned: String = part
            .filename
            .chars()
            .filter(|c| !c.is_control())
            .map(|c| {
                if matches!(c, '"' | '\\' | '/') {
                    '_'
                } else {
                    c
                }
            })
            .take(MAX_FILENAME_CHARS)
            .collect();
        let cleaned = cleaned.trim();

        let content_id = part
            .content_id
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .to_owned();
        let content_id =
            (part.inline && is_message_id(&format!("<{content_id}>"))).then_some(content_id);

        let filename = if !cleaned.is_empty() {
            cleaned.to_owned()
        } else if content_id.is_some() {
            "image".to_owned()
        } else {
            "attachment".to_owned()
        };

        Self {
            content_type,
            filename,
            content_id,
            data: part.data,
        }
    }

    /// The plain `type/subtype`.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    /// The file name: no control characters, quotes, backslashes or
    /// slashes; never empty.
    pub fn filename(&self) -> &str {
        &self.filename
    }

    /// The id the forwarded HTML refers to it by, without angle brackets,
    /// when it is shown inline. `None` for a file that is only attached.
    pub fn content_id(&self) -> Option<&str> {
        self.content_id.as_deref()
    }

    /// Its bytes.
    pub fn data(&self) -> &[u8] {
        &self.data
    }
}

/// How an answer carries the message it answers, the way Gmail does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginalStyle {
    /// Below a "Forwarded message" block, with its pictures and its
    /// attachments.
    Forward,
    /// Quoted below an "On …, … wrote:" line, with the pictures it shows
    /// but not its attachments.
    Quote,
}

/// The message an answer carries below its own text: who wrote it and
/// when, its text, its HTML version and its pictures (and, forwarded, its
/// attachments).
///
/// Everything in it goes into the body of the outgoing message, never its
/// headers, except what [`Attachment`] made safe. The HTML is the
/// sender's, unchanged: it goes to the recipient as Gmail would send it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedOriginal {
    /// Forwarded or quoted.
    pub style: OriginalStyle,
    /// Who wrote the original: `Name <address>`, or the address.
    pub from: String,
    /// When the original was received.
    pub date: DateTime<Utc>,
    /// The original's subject.
    pub subject: String,
    /// Who the original was sent to, as its `To` header says.
    pub to: String,
    /// The original as plain text.
    pub text: String,
    /// The original's HTML version, as the sender wrote it, if it has one.
    pub html: Option<String>,
    attachments: Vec<Attachment>,
}

impl CarriedOriginal {
    /// The original `email` with its `content` and `parts`, carried in
    /// `style`. A quote keeps only the pictures its HTML shows. Refuses,
    /// with [`EmailError::ForwardTooLarge`], parts of more than
    /// [`MAX_FORWARDED_BYTES`] together.
    pub fn new(
        email: &Email,
        content: &MessageContent,
        parts: Vec<MessagePart>,
        style: OriginalStyle,
    ) -> Result<Self, EmailError> {
        let total: usize = parts.iter().map(|part| part.data.len()).sum();

        if total > MAX_FORWARDED_BYTES {
            return Err(EmailError::ForwardTooLarge);
        }

        let name = email.sender.name.trim();
        let address = email.sender.address.trim();
        let from = if name.is_empty() {
            address.to_owned()
        } else {
            format!("{name} <{address}>")
        };

        let attachments = parts
            .into_iter()
            .map(Attachment::new)
            .filter(|attachment| {
                style == OriginalStyle::Forward || attachment.content_id().is_some()
            })
            .collect();

        Ok(Self {
            style,
            from,
            date: email.received_at,
            subject: email.subject.clone(),
            to: content.to.clone(),
            text: content.text.clone(),
            html: content.html.clone(),
            attachments,
        })
    }

    /// The original's pictures and attachments, made safe to name.
    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }
}

/// A message that passed validation and is ready to send.
///
/// The only way to build one is [`OutgoingEmail::new`], so holding one
/// proves its recipients are plain addresses and its subject is one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingEmail {
    to: Vec<String>,
    subject: String,
    body: String,
    thread: Option<ReplyThread>,
    carried: Option<Box<CarriedOriginal>>,
}

impl OutgoingEmail {
    /// Validate a message someone wrote.
    ///
    /// `to` is one or more addresses separated by commas. The subject is
    /// trimmed and must be a single line. Subject and body may not both be
    /// blank.
    pub fn new(to: &str, subject: &str, body: &str) -> Result<Self, EmailError> {
        let recipients: Vec<String> = to
            .split(',')
            .map(str::trim)
            .filter(|address| !address.is_empty())
            .map(str::to_owned)
            .collect();

        if recipients.is_empty() {
            return Err(EmailError::NoRecipients);
        }

        if recipients.len() > MAX_RECIPIENTS {
            return Err(EmailError::TooManyRecipients);
        }

        if let Some(invalid) = recipients.iter().find(|address| !is_address(address)) {
            return Err(EmailError::InvalidRecipient(invalid.clone()));
        }

        let subject = subject.trim();

        // A line break in a header would start a new header.
        if subject.chars().any(char::is_control) {
            return Err(EmailError::SubjectNotOneLine);
        }

        if subject.chars().count() > MAX_SUBJECT_CHARS {
            return Err(EmailError::SubjectTooLong);
        }

        if body.chars().count() > MAX_OUTGOING_BODY_CHARS {
            return Err(EmailError::BodyTooLong);
        }

        if subject.is_empty() && body.trim().is_empty() {
            return Err(EmailError::EmptyMessage);
        }

        Ok(Self {
            to: recipients,
            subject: subject.to_owned(),
            body: body.to_owned(),
            thread: None,
            carried: None,
        })
    }

    /// The same message, sent as an answer in `thread`.
    #[must_use]
    pub fn in_thread(mut self, thread: ReplyThread) -> Self {
        self.thread = Some(thread);
        self
    }

    /// The conversation this message answers in, if it is an answer.
    pub fn thread(&self) -> Option<&ReplyThread> {
        self.thread.as_ref()
    }

    /// The same message, carrying `original` below its text, forwarded or
    /// quoted.
    #[must_use]
    pub fn carrying(mut self, original: CarriedOriginal) -> Self {
        self.carried = Some(Box::new(original));
        self
    }

    /// The message this one forwards or quotes, if it carries one.
    pub fn carried(&self) -> Option<&CarriedOriginal> {
        self.carried.as_deref()
    }

    /// The validated recipient addresses.
    pub fn to(&self) -> &[String] {
        &self.to
    }

    /// The validated, single-line subject; may be empty.
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The message text.
    pub fn body(&self) -> &str {
        &self.body
    }
}

/// The state of an owner's import as it is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredImportStatus {
    /// Older mail is still being copied, page by page.
    Running,
    /// Every inbox message that existed when the import started is copied.
    /// New mail keeps arriving through the history check.
    Completed,
    /// The import stopped on an error it could not get past.
    Failed,
    /// The person signed in without granting mailbox access.
    AccessNotGranted,
}

/// The stored record of an owner's import, and where it is in the mailbox.
///
/// An import has two cursors. `history_id` is Gmail's position in the
/// mailbox's change log: everything after it is fetched as new mail.
/// `page_token` is how far the copy of older mail has come. Both survive the
/// mailbox key, so the next sign-in carries on instead of starting over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRecord {
    /// What state the import is in.
    pub status: StoredImportStatus,
    /// When the mailbox was last connected, or found not granted.
    pub started_at: DateTime<Utc>,
    /// When the import last stored something or checked for new mail. An
    /// import that stops moving for [`IMPORT_STALE_AFTER`](crate::service::IMPORT_STALE_AFTER)
    /// is shown as paused.
    pub progressed_at: DateTime<Utc>,
    /// When the copy of older mail finished, if it has.
    pub finished_at: Option<DateTime<Utc>>,
    /// Gmail's change-log position after the last check for new mail.
    /// `None` until the first connection takes one.
    pub history_id: Option<String>,
    /// Where the copy of older mail resumes. `None` means from the newest,
    /// unless `older_mail_complete` says there is nothing left to copy.
    pub page_token: Option<String>,
    /// Whether every older inbox message is copied.
    pub older_mail_complete: bool,
    /// How many messages the inbox held when the import last took its
    /// position, to show progress against. An estimate.
    pub inbox_total: Option<u32>,
}

/// The state of an owner's import as people see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStatus {
    /// Nothing has been imported for this person yet.
    NeverRun,
    /// The person signed in without granting mailbox access.
    AccessNotGranted,
    /// Older mail is being copied right now.
    Running {
        /// How many emails are stored so far.
        stored: u32,
        /// Roughly how many the inbox holds.
        inbox_total: Option<u32>,
    },
    /// Older mail is only partly copied and nothing is copying it: the
    /// mailbox key expired or the service restarted. Signing in again
    /// carries on from where it stopped.
    Paused {
        /// How many emails are stored so far.
        stored: u32,
        /// Roughly how many the inbox holds.
        inbox_total: Option<u32>,
    },
    /// Every older message is copied.
    Completed {
        /// How many emails are stored.
        stored: u32,
        /// When the copy finished.
        finished_at: DateTime<Utc>,
    },
    /// The import stopped on an error.
    Failed {
        /// How many emails are stored.
        stored: u32,
    },
}

/// Whether Gyre can reach a person's mailbox now, and how the import
/// stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxAccess {
    /// Until when Gyre can reach the mailbox: the end of the access Google
    /// gave at the last sign-in. `None` when it cannot reach it now.
    pub connected_until: Option<DateTime<Utc>>,
    /// The state of the import.
    pub import: ImportStatus,
}

/// What the home page shows: the import's state and the stored emails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inbox {
    /// Whether the mailbox is connected right now, which opening, sending
    /// and fetching new mail need.
    pub mailbox_connected: bool,
    /// The state of the import.
    pub import: ImportStatus,
    /// The conversations with the newest mail, newest first.
    pub conversations: Vec<Conversation>,
    /// Whether more, older conversations are stored than this holds.
    pub has_more: bool,
}

/// A conversation as a list shows it: Gmail's thread, summed up by its
/// newest message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// The newest message shown, which opening the conversation goes to.
    pub latest: Email,
    /// How many of its messages are shown.
    pub count: u32,
    /// Whether any of them is unread.
    pub unread: bool,
    /// Whether any of them is starred.
    pub starred: bool,
    /// Who wrote its messages, oldest first, each once: a display name, or
    /// the address when the message gave no name.
    pub senders: Vec<String>,
}

impl Conversation {
    /// Sum up `messages`, oldest first. `None` when there are none.
    pub fn from_messages(messages: Vec<LabelledEmail>) -> Option<Self> {
        let starred = messages.iter().any(|(_, labels)| {
            labels
                .as_ref()
                .is_some_and(|labels| labels.iter().any(|label| label == "STARRED"))
        });
        let messages: Vec<Email> = messages.into_iter().map(|(message, _)| message).collect();
        let mut senders: Vec<String> = Vec::new();

        for message in &messages {
            let name = message.sender.name.trim();
            let sender = if name.is_empty() {
                message.sender.address.trim()
            } else {
                name
            };

            if !sender.is_empty() && !senders.iter().any(|known| known == sender) {
                senders.push(sender.to_owned());
            }
        }

        let count = u32::try_from(messages.len()).unwrap_or(u32::MAX);
        let unread = messages.iter().any(|message| message.unread);
        let latest = messages
            .into_iter()
            .max_by_key(|message| message.received_at)?;

        Some(Self {
            latest,
            count,
            unread,
            starred,
            senders,
        })
    }
}

/// A stored email with its labels: `None` for one copied before labels
/// were kept.
pub type LabelledEmail = (Email, Option<Vec<String>>);

/// Which messages of a conversation are shown, given where it is looked
/// at. Spam and Trash show their own messages; everywhere else leaves spam
/// and trashed messages out, as Gmail does.
pub fn shown_in_conversation(folder: Option<Folder>, labels: Option<&[String]>) -> bool {
    let has = |label: &str| labels.is_some_and(|labels| labels.iter().any(|kept| kept == label));

    match folder {
        Some(Folder::Spam) => has("SPAM"),
        Some(Folder::Trash) => has("TRASH"),
        _ => !has("SPAM") && !has("TRASH"),
    }
}

/// Where a mailbox stands right now, taken when an import starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxPosition {
    /// Gmail's change-log position: changes after it are new.
    pub history_id: String,
    /// How many messages the mailbox holds, if the provider says. Named
    /// for the inbox, which was all an import once copied; the stored
    /// column keeps that name.
    pub inbox_total: Option<u32>,
}

/// One page of the mailbox's message ids, newest first, every folder
/// included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxPage {
    /// The provider's ids of the messages on this page.
    pub ids: Vec<String>,
    /// Where the next, older page starts. `None` on the last page.
    pub next_page_token: Option<String>,
}

/// What changed in a mailbox since a change-log position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxChanges {
    /// Every message that was added, deleted or relabelled, each once.
    pub message_ids: Vec<String>,
    /// The position after these changes: where the next check starts.
    pub history_id: String,
}

/// Messages looked up by id, split by whether they still exist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageLookup {
    /// The messages that exist, in whatever folders, with their list fields.
    pub found: Vec<FetchedEmail>,
    /// The ids of messages that are deleted for good.
    pub absent: Vec<String>,
}

/// What one step of copying older mail achieved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backfill {
    /// A page was copied and older ones remain.
    More,
    /// Every older message is copied.
    Done,
    /// The mailbox is not connected, so nothing can be copied until the
    /// person signs in again.
    Disconnected,
}

/// Whether a check for new mail could reach the mailbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewMail {
    /// The mailbox was checked and the stored emails brought up to date.
    Checked,
    /// The mailbox is not connected.
    Disconnected,
}

/// Why the mail provider did not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum MailError {
    /// The provider refused the access token: it expired, was revoked, or
    /// never covered the mailbox.
    #[error("the mail provider refused the access token")]
    AccessRejected,

    /// The provider has no such message: it was deleted since the import.
    #[error("the mail provider has no such message")]
    NotFound,

    /// The change-log position is too old for the provider to answer from
    /// (Gmail keeps about a week). The mailbox must be read afresh.
    #[error("the mail provider no longer has changes from that position")]
    HistoryExpired,

    /// The provider refused to send the message, and says why.
    #[error("the mail provider refused the message: {0}")]
    Rejected(String),

    /// A message's pictures and attachments are more than may be forwarded
    /// ([`MAX_FORWARDED_BYTES`]).
    #[error("the message is too large to forward")]
    TooLarge,

    /// The provider refused because the person's quota is used up for now
    /// (Gmail counts units per user per minute). Waiting works; retrying
    /// sooner only spends more of the quota.
    #[error("the mail provider's rate limit was reached")]
    RateLimited,

    /// The provider could not be reached or answered unexpectedly.
    #[error("the mail provider is unavailable")]
    Unavailable(#[source] anyhow::Error),
}

/// Why an email operation failed.
#[derive(Debug, thiserror::Error)]
pub enum EmailError {
    /// The person has no such email, or it is gone from their mailbox, or
    /// the part of it that was asked for does not exist.
    #[error("email not found")]
    NotFound,

    /// The mailbox is not connected: the person signed in too long ago,
    /// signed in without granting access, or the service restarted. Signing
    /// in again connects it.
    #[error("connect Gmail to continue")]
    MailboxNotConnected,

    /// More than [`MAX_MARKED`] emails were to be marked at once.
    #[error("at most {MAX_MARKED} emails can be marked at once")]
    TooManyMarked,

    /// The message has no recipient.
    #[error("add at least one recipient")]
    NoRecipients,

    /// The message has more than [`MAX_RECIPIENTS`] recipients.
    #[error("a message can have at most {MAX_RECIPIENTS} recipients")]
    TooManyRecipients,

    /// A recipient is not a plain email address.
    #[error("\"{0}\" is not an email address; use the form name@example.com")]
    InvalidRecipient(String),

    /// The subject contains a line break or another control character.
    #[error("the subject must be a single line")]
    SubjectNotOneLine,

    /// The subject is longer than [`MAX_SUBJECT_CHARS`].
    #[error("the subject must be at most {MAX_SUBJECT_CHARS} characters")]
    SubjectTooLong,

    /// The text is longer than [`MAX_OUTGOING_BODY_CHARS`].
    #[error("the message must be at most {MAX_OUTGOING_BODY_CHARS} characters")]
    BodyTooLong,

    /// Neither a subject nor any text was written.
    #[error("write a subject or a message before sending")]
    EmptyMessage,

    /// The pictures and attachments of the message being forwarded are
    /// more than [`MAX_FORWARDED_BYTES`].
    #[error("the original's pictures and attachments are too large to send (25 MB at most)")]
    ForwardTooLarge,

    /// The mail provider refused to send the message.
    #[error("Gmail did not accept the message: {0}")]
    SendRejected(String),

    /// The mail provider could not be reached. Trying again may work.
    #[error("Gmail could not be reached; try again")]
    MailUnavailable,

    /// An image in an email could not be fetched from its sender's server,
    /// or what came back was not an image that may be shown.
    #[error("the image could not be loaded")]
    ImageUnavailable,

    /// The mail provider's per-minute limit for this person is used up.
    /// Trying again after a minute works.
    #[error("Gmail is busy; try again in a minute")]
    RateLimited,

    /// Storage or another dependency failed. The cause is for logs, never for
    /// callers.
    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}
