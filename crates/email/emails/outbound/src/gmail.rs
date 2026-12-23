//! Gmail as the mail provider, through the Gmail REST API.
//!
//! Importing uses four calls, none of which returns a body:
//!
//! - `users.getProfile` gives the mailbox's change-log position
//!   (`historyId`) and its size.
//! - `messages.list` with `includeSpamTrash=true` pages through the ids of
//!   every message in the mailbox, newest first.
//! - `history.list` lists the messages that changed since a position.
//! - `messages.get` with `format=metadata` reads one message's headers
//!   (From, To, Subject), snippet and labels. Gmail's system labels in
//!   [`KEPT_LABELS`](emails_core::models::KEPT_LABELS) and the ids of labels the person made are kept.
//! - `labels.list` gives the names of the labels the person made.
//!
//! Reads are paced to stay under Gmail's per-user quota (15,000 units a
//! minute for Gyre's Cloud project; `messages.get` with `format=metadata`
//! costs 20). A call Gmail fails on its side is
//! retried with growing delays; a rate limit is reported as
//! [`MailError::RateLimited`] for the caller to wait out, and slows the
//! reads that follow.
//!
//! Opening a message is one `messages.get` with `format=full`; its text
//! parts arrive inline and attachments are left behind. Marking messages as
//! read, unread or starred, or moving them to Trash, is one
//! `messages.batchModify` that changes only the labels
//! [`Mark`](emails_core::models::Mark) names. Nothing here deletes a message. Sending is one `messages.send` with the
//! message as RFC 5322 text.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::Context;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD},
};
use chrono::DateTime;
use emails_core::{
    models::{
        Attachment, CarriedOriginal, FetchedEmail, MailAccessToken, MailError, MailboxChanges,
        MailboxPage, MailboxPosition, Mark, MessageContent, MessageLookup, MessagePart,
        OriginalStyle, OutgoingEmail, Sender, ThreadHeaders, UserLabel, is_kept_label,
        is_user_label_id,
    },
    ports::MailProvider,
};
use futures_util::StreamExt;
use reqwest::{Response, StatusCode};
use serde::Deserialize;

#[cfg(test)]
mod test;

const GMAIL_BASE_URL: &str = "https://gmail.googleapis.com";

/// Where Google withdraws a permission it granted, given any token from it.
const GOOGLE_REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";

/// Longest one Gmail request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Longest downloading one attachment, or sending a forward, may take: a
/// forward can carry 25 MB.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

// The boundaries between the parts of a forward, and of its upload. Every
// part's content is base64, whose lines never start with `-`, and every
// header line written here starts with a name or a space, so no line of
// content can be taken for a boundary. None is the start of another.
const MIXED_BOUNDARY: &str = "=_gyre_mixed";
const RELATED_BOUNDARY: &str = "=_gyre_related";
const ALTERNATIVE_BOUNDARY: &str = "=_gyre_alternative";
const UPLOAD_BOUNDARY: &str = "=_gyre_upload";

/// Most characters of an encoded file name on one header line.
const FILENAME_CHUNK_CHARS: usize = 60;

/// Most message reads in flight at once. Reads start evenly spaced at the
/// read rate, so this only matters when Gmail answers slowly: four keep up
/// with 10 a second while Gmail answers within 400 ms, and stay clear of
/// Gmail's limit on concurrent requests per user.
const FETCH_CONCURRENCY: usize = 4;

/// How many times one message read that Gmail rate-limits is tried again,
/// on its own, before the page it belongs to gives up and the import waits
/// out the minute.
const MAX_RATE_LIMIT_RETRIES: u32 = 2;

/// The wait before a rate-limited read is tried again; it doubles each
/// time. Gmail's per-second limits clear within a second or two.
const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(1);

/// Most messages read per second. Each `messages.get` with
/// `format=metadata` costs 20 quota units (60 for `full`, as when an email
/// is opened). Gyre's Cloud project allows 15,000 units per user per minute
/// (raised from Gmail's default of 6,000; "Units per minute per user" in
/// the Gmail API's quotas): 750 metadata reads a minute at most. 10 a
/// second is 12,000 units, leaving a fifth for the change-log checks, label
/// reads, page lists and opened emails that run alongside. It reads about
/// 600 messages a minute. A project still on the default is slowed to what
/// it allows by the first rate limits. Refused calls count against the
/// minute too, which is why the pace must stay under the limit rather than
/// probe it. See <https://developers.google.com/workspace/gmail/api/reference/quota>.
pub const MAX_MESSAGES_PER_SECOND: u32 = 10;

/// The slowest the reads are throttled to after rate limits.
pub const MIN_MESSAGES_PER_SECOND: u32 = 2;

/// Error reasons Gmail gives when a per-user or per-project limit is used
/// up. It answers 403 with one of these as often as it answers 429.
const RATE_LIMIT_REASONS: [&str; 3] = [
    "rateLimitExceeded",
    "userRateLimitExceeded",
    "quotaExceeded",
];

/// How many times a call that failed on Gmail's side (5xx) is tried again.
/// Rate limits are not retried here: retrying within the minute only spends
/// more of the same minute's quota.
const MAX_RETRIES: u32 = 4;

/// The wait before the first retry; it doubles with each one after.
const FIRST_RETRY_DELAY: Duration = Duration::from_millis(500);

/// Most change-log pages one check reads. Each holds up to 500 changes, so
/// this is only reached after a very long gap; the rest waits for the next
/// check, which starts where this one stopped.
const MAX_HISTORY_PAGES: usize = 20;

/// Width HTML-only messages are wrapped to when converted to text.
const HTML_TEXT_WIDTH: usize = 100;

/// Longest line of base64 in a message body (RFC 2045).
const BASE64_LINE_CHARS: usize = 76;

/// Most bytes of subject text in one RFC 2047 encoded word. A header line
/// holding an encoded word may be 76 characters; this many bytes fit once
/// base64-encoded, wrapped in `=?UTF-8?B?…?=` and put after `Subject: `.
const ENCODED_WORD_BYTES: usize = 39;

/// [`MailProvider`] backed by the Gmail API.
#[derive(Clone)]
pub struct GmailMailProvider {
    http: reqwest::Client,
    base_url: String,
    /// Google's endpoint for withdrawing a permission.
    revoke_url: String,
    /// The read rate now, in messages a second. It halves after each page
    /// Gmail rate-limited and creeps back up after each page that went
    /// through cleanly, so a project with a lower limit, or a mailbox other
    /// apps also read, settles at a pace Gmail accepts.
    messages_per_second: Arc<AtomicU32>,
    /// When the next message read may start. Reads are spaced evenly at
    /// the read rate, never sent in bursts: Gmail counts its per-user
    /// limit over seconds, not only minutes.
    next_read: Arc<Mutex<tokio::time::Instant>>,
    /// The first wait before a rate-limited read is tried again.
    rate_limit_backoff: Duration,
}

impl GmailMailProvider {
    /// A provider that talks to Gmail itself.
    pub fn new() -> anyhow::Result<Self> {
        let mut provider = Self::with_base_url(GMAIL_BASE_URL)?;
        provider.revoke_url = GOOGLE_REVOKE_URL.to_owned();
        Ok(provider)
    }

    /// A provider that talks to a Gmail-compatible API at `base_url`.
    pub fn with_base_url(base_url: &str) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .context("failed to build the HTTP client")?;

        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
            // A test server answers revocations beside the rest.
            revoke_url: format!("{}/revoke", base_url.trim_end_matches('/')),
            messages_per_second: Arc::new(AtomicU32::new(MAX_MESSAGES_PER_SECOND)),
            next_read: Arc::new(Mutex::new(tokio::time::Instant::now())),
            rate_limit_backoff: RATE_LIMIT_BACKOFF,
        })
    }

    /// Wait for this read's turn: the next free slot, one read-rate gap
    /// after the one before, shared by every read in flight.
    async fn wait_for_read_slot(&self) {
        let gap = Duration::from_secs_f64(1.0 / f64::from(self.messages_per_second().max(1)));

        let slot = {
            let mut next = self
                .next_read
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let slot = (*next).max(tokio::time::Instant::now());
            *next = slot + gap;
            slot
        };

        tokio::time::sleep_until(slot).await;
    }

    /// One message's metadata, in its turn. A read Gmail rate-limits is
    /// tried again on its own after a short, growing wait, up to
    /// [`MAX_RATE_LIMIT_RETRIES`] times. The flag says whether Gmail
    /// rate-limited it at all, so the caller can slow the reads down.
    async fn fetch_message_paced(
        &self,
        access: &MailAccessToken,
        id: &str,
    ) -> (Result<Option<Message>, MailError>, bool) {
        let mut backoff = self.rate_limit_backoff;
        let mut limited = false;
        let mut retries = 0;

        loop {
            self.wait_for_read_slot().await;

            match self.fetch_message(access, id).await {
                Err(MailError::RateLimited) if retries < MAX_RATE_LIMIT_RETRIES => {
                    limited = true;
                    retries += 1;
                    tracing::debug!(?backoff, "Gmail rate-limited a read; trying it again");
                    tokio::time::sleep(backoff).await;
                    backoff *= 2;
                }
                Err(MailError::RateLimited) => return (Err(MailError::RateLimited), true),
                other => return (other, limited),
            }
        }
    }

    /// The read rate now, in messages a second.
    pub fn messages_per_second(&self) -> u32 {
        self.messages_per_second.load(Ordering::Relaxed)
    }

    /// Halve the read rate: Gmail said the quota is used up.
    fn slow_down(&self) {
        let _ =
            self.messages_per_second
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |rate| {
                    Some((rate / 2).max(MIN_MESSAGES_PER_SECOND))
                });
    }

    /// Raise the read rate a step, up to the most the quota allows.
    fn speed_up(&self) {
        let _ =
            self.messages_per_second
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |rate| {
                    Some((rate + 1).min(MAX_MESSAGES_PER_SECOND))
                });
    }

    fn user_url(&self) -> String {
        format!("{}/gmail/v1/users/me", self.base_url)
    }

    fn messages_url(&self) -> String {
        format!("{}/messages", self.user_url())
    }

    /// Send the request `build` makes, building and sending it again after
    /// a pause when Gmail answers with a server error. Any other answer, or
    /// the last retry's, is returned as it is.
    async fn send_retrying(
        &self,
        build: impl Fn() -> reqwest::RequestBuilder,
    ) -> Result<Response, MailError> {
        let mut delay = FIRST_RETRY_DELAY;

        for _ in 0..MAX_RETRIES {
            let response = build().send().await.map_err(unavailable)?;
            let status = response.status();

            if !status.is_server_error() {
                return Ok(response);
            }

            tracing::debug!(%status, ?delay, "Gmail failed on its side; retrying");
            tokio::time::sleep(delay).await;
            delay *= 2;
        }

        build().send().await.map_err(unavailable)
    }

    /// One message's metadata. `None` when the message is gone: deleted
    /// between the list and this call.
    async fn fetch_message(
        &self,
        access: &MailAccessToken,
        id: &str,
    ) -> Result<Option<Message>, MailError> {
        let url = format!("{}/{id}", self.messages_url());
        let response = self
            .send_retrying(|| {
                self.http.get(&url).bearer_auth(access.expose()).query(&[
                    ("format", "metadata"),
                    ("metadataHeaders", "From"),
                    ("metadataHeaders", "To"),
                    ("metadataHeaders", "Subject"),
                ])
            })
            .await?;

        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }

        accepted(response)
            .await?
            .json()
            .await
            .map(Some)
            .map_err(unavailable)
    }

    /// GET `url` with `query`, retrying server errors, and read the answer
    /// as `T`.
    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        access: &MailAccessToken,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<T, MailError> {
        let response = self
            .send_retrying(|| self.http.get(url).bearer_auth(access.expose()).query(query))
            .await?;

        accepted(response).await?.json().await.map_err(unavailable)
    }
}

/// A transport failure as a [`MailError`], with the request URL stripped so
/// it cannot reach a log.
fn unavailable(error: reqwest::Error) -> MailError {
    MailError::Unavailable(anyhow::Error::new(error.without_url()))
}

/// Pass a successful response through; turn anything else into the error it
/// means.
async fn accepted(response: Response) -> Result<Response, MailError> {
    let status = response.status();

    if status.is_success() {
        return Ok(response);
    }

    // 401 is how Gmail refuses a token that expired or was revoked.
    if status == StatusCode::UNAUTHORIZED {
        return Err(MailError::AccessRejected);
    }

    if status == StatusCode::NOT_FOUND {
        return Err(MailError::NotFound);
    }

    // Anything else is Google's to explain, and its message says what to
    // fix: the Gmail API not being enabled for the project answers 403 here.
    let body = response.json::<ErrorResponse>().await.ok();

    // Gmail answers 429, or 403 with a rate-limit reason, when a limit is
    // reached.
    let rate_limited = status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && body.as_ref().is_some_and(|body| {
                body.error
                    .errors
                    .iter()
                    .any(|detail| RATE_LIMIT_REASONS.contains(&detail.reason.as_str()))
            }));

    if rate_limited {
        log_rate_limit(status, body.as_ref());
        return Err(MailError::RateLimited);
    }

    let reason = body.map_or_else(|| "no error message".to_owned(), |body| body.error.message);

    // 400 is Gmail refusing the request itself, such as a message it will
    // not send.
    if status == StatusCode::BAD_REQUEST {
        return Err(MailError::Rejected(reason));
    }

    Err(MailError::Unavailable(anyhow::anyhow!(
        "Gmail answered {status}: {reason}"
    )))
}

/// Say which of Gmail's limits refused a call. Gmail's answer to a rate
/// limit names the limit and the Cloud project ("Quota exceeded for quota
/// metric 'Queries' and limit 'Queries per minute per user'…"), never the
/// person or the message, so it is logged as it is.
fn log_rate_limit(status: StatusCode, body: Option<&ErrorResponse>) {
    let reasons = body.map_or_else(String::new, |body| {
        body.error
            .errors
            .iter()
            .map(|detail| detail.reason.as_str())
            .collect::<Vec<_>>()
            .join(",")
    });
    let limit = body.map_or("", |body| body.error.message.as_str());

    tracing::info!(%status, reasons, limit, "Gmail rate limit");
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    message: String,
    /// Machine-readable details; `reason` says, among other things, which
    /// limit was reached.
    #[serde(default)]
    errors: Vec<ErrorDetail>,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    reason: String,
}

/// `messages.list`: Gmail omits `messages` when nothing matches, and
/// `nextPageToken` on the last page.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageList {
    #[serde(default)]
    messages: Vec<MessageRef>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct MessageRef {
    id: String,
}

/// `users.getProfile`, the part read here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    history_id: String,
    messages_total: Option<u32>,
}

/// `labels.list`.
#[derive(Deserialize)]
struct LabelList {
    #[serde(default)]
    labels: Vec<LabelEntry>,
}

/// One label in `labels.list`, the parts read here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LabelEntry {
    id: String,
    name: String,
    /// `system` or `user`.
    #[serde(rename = "type", default)]
    kind: String,
    /// `labelHide` when the person hid it from Gmail's own list.
    label_list_visibility: Option<String>,
}

/// `history.list`: one page of the change log. `history` is omitted when
/// nothing changed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryList {
    #[serde(default)]
    history: Vec<HistoryRecord>,
    /// The mailbox's position now.
    history_id: String,
    next_page_token: Option<String>,
}

/// One change. `messages` names every message it touched, whatever the
/// kind of change: added, deleted, or relabelled.
#[derive(Deserialize)]
struct HistoryRecord {
    #[serde(default)]
    messages: Vec<MessageRef>,
}

/// `messages.get` with `format=metadata`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: String,
    thread_id: String,
    #[serde(default)]
    label_ids: Vec<String>,
    /// A short preview, HTML-escaped by Gmail.
    #[serde(default)]
    snippet: String,
    /// When Gmail received the message: milliseconds since the epoch, as a
    /// string.
    internal_date: Option<String>,
    payload: Option<Payload>,
}

/// One node of a message's MIME tree. `format=metadata` fills only the
/// headers; `format=full` fills the rest.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    #[serde(default)]
    mime_type: String,
    /// Set on attachments; empty on the message's own text.
    #[serde(default)]
    filename: String,
    #[serde(default)]
    headers: Vec<Header>,
    body: Option<PartBody>,
    #[serde(default)]
    parts: Vec<Payload>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PartBody {
    /// The part's bytes, base64url-encoded. Absent on attachments, which
    /// Gmail serves separately.
    data: Option<String>,
    /// Where Gmail serves the bytes of an attachment.
    attachment_id: Option<String>,
    /// How many bytes the part holds.
    #[serde(default)]
    size: usize,
}

/// `messages.attachments.get`.
#[derive(Deserialize)]
struct AttachmentData {
    /// The attachment's bytes, base64url-encoded.
    data: String,
}

/// Decode Gmail's base64url, padded or not.
fn decode_base64url(data: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok()
}

/// Whether `id` can go into an address as it is: Gmail's attachment ids are
/// base64url.
fn is_attachment_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

impl Payload {
    fn header(&self, name: &str) -> &str {
        // Header names are case-insensitive.
        self.headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case(name))
            .map_or("", |header| header.value.as_str())
    }

    /// The first inline part of this MIME type anywhere in the tree, in
    /// document order. Attachments are skipped.
    fn find_inline(&self, mime_type: &str) -> Option<&Payload> {
        let is_match = self.mime_type.eq_ignore_ascii_case(mime_type)
            && self.filename.is_empty()
            && self.body.as_ref().is_some_and(|body| body.data.is_some());

        if is_match {
            return Some(self);
        }

        self.parts
            .iter()
            .find_map(|part| part.find_inline(mime_type))
    }

    /// This part's bytes as text, decoded from the charset its
    /// `Content-Type` names (UTF-8 when it names none or an unknown one).
    fn text(&self) -> Option<String> {
        let data = self.body.as_ref()?.data.as_deref()?;

        // Gmail pads its base64url; tolerate either form.
        let bytes = decode_base64url(data)?;

        let charset = self
            .header("Content-Type")
            .split(';')
            .filter_map(|parameter| parameter.trim().split_once('='))
            .find(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
            .map(|(_, value)| value.trim().trim_matches('"'));

        let encoding = charset
            .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
            .unwrap_or(encoding_rs::UTF_8);

        let (text, _, _) = encoding.decode(&bytes);

        Some(text.into_owned())
    }
}

/// The text of a message, for reading: its plain-text part, or failing that
/// its HTML part converted to text. Empty when it has neither.
///
/// This is the text version only: any HTML in it has been turned into text.
fn readable_text(payload: &Payload) -> String {
    if let Some(text) = payload.find_inline("text/plain").and_then(Payload::text) {
        return text;
    }

    payload
        .find_inline("text/html")
        .and_then(Payload::text)
        .and_then(|html| html2text::from_read(html.as_bytes(), HTML_TEXT_WIDTH).ok())
        .unwrap_or_default()
}

/// The parts of a message a forward carries as pictures and attachments:
/// every leaf of its MIME tree that has bytes, except `body` (its text and
/// HTML versions) and other unnamed text. An attached email is taken whole.
fn file_parts<'a>(part: &'a Payload, body: &[&Payload], found: &mut Vec<&'a Payload>) {
    let mime_type = part.mime_type.to_ascii_lowercase();
    let has_bytes = part
        .body
        .as_ref()
        .is_some_and(|bytes| bytes.data.is_some() || bytes.attachment_id.is_some());

    if !part.parts.is_empty() && !(mime_type == "message/rfc822" && has_bytes) {
        for child in &part.parts {
            file_parts(child, body, found);
        }
        return;
    }

    let is_body = body.iter().any(|text| std::ptr::eq(*text, part));
    let named = !part.filename.is_empty() || !part.header("Content-ID").is_empty();
    let unnamed_text = !named && (mime_type == "text/plain" || mime_type == "text/html");

    if has_bytes && !is_body && !unnamed_text && !mime_type.starts_with("multipart/") {
        found.push(part);
    }
}

/// Whether a part is shown inside its message rather than offered as a
/// file: it says so, or it says nothing and the HTML can refer to it.
fn is_inline(part: &Payload) -> bool {
    let disposition = part
        .header("Content-Disposition")
        .trim()
        .to_ascii_lowercase();

    if disposition.is_empty() {
        !part.header("Content-ID").is_empty()
    } else {
        disposition.starts_with("inline")
    }
}

/// `bytes` as base64, in lines short enough for email (RFC 2045).
fn base64_lines(bytes: &[u8]) -> String {
    STANDARD
        .encode(bytes)
        .as_bytes()
        .chunks(BASE64_LINE_CHARS)
        .filter_map(|line| std::str::from_utf8(line).ok())
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// `text` made safe to put in HTML as text.
fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }

    escaped
}

/// Plain text as HTML: escaped, its line breaks kept.
fn text_as_html(text: &str) -> String {
    escape_html(&text.replace("\r\n", "\n")).replace('\n', "<br>\n")
}

/// What is between an HTML document's `<body>` and `</body>`, or all of it
/// when it has no body element. A forward shows the original inside its
/// own page, as Gmail does.
fn html_body(html: &str) -> &str {
    // ASCII lowercasing keeps every byte where it was.
    let lower = html.to_ascii_lowercase();

    let Some(start) = lower
        .find("<body")
        .and_then(|at| lower[at..].find('>').map(|end| at + end + 1))
    else {
        return html;
    };

    let end = lower[start..]
        .rfind("</body")
        .map_or(html.len(), |end| start + end);

    &html[start..end]
}

/// When the original was received, as Gmail writes it above a forward or
/// a quote.
fn original_date(original: &CarriedOriginal) -> String {
    original
        .date
        .format("%a, %b %-d, %Y at %-I:%M %p UTC")
        .to_string()
}

/// The lines Gmail puts above a forwarded message.
fn forwarded_intro(original: &CarriedOriginal) -> [String; 5] {
    [
        "---------- Forwarded message ---------".to_owned(),
        format!("From: {}", original.from),
        format!("Date: {}", original_date(original)),
        format!("Subject: {}", original.subject),
        format!("To: {}", original.to),
    ]
}

/// The line Gmail puts above a quoted message.
fn quote_intro(original: &CarriedOriginal) -> String {
    format!("On {}, {} wrote:", original_date(original), original.from)
}

/// The person's words, then the original, forwarded or quoted, as plain
/// text.
fn carried_text(body: &str, original: &CarriedOriginal) -> String {
    let rest = match original.style {
        OriginalStyle::Forward => format!(
            "{}\n\n{}",
            forwarded_intro(original).join("\n"),
            original.text
        ),
        OriginalStyle::Quote => {
            let quoted = original
                .text
                .replace("\r\n", "\n")
                .trim_end()
                .split('\n')
                .map(|line| {
                    if line.is_empty() {
                        ">".to_owned()
                    } else {
                        format!("> {line}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            format!("{}\n{quoted}", quote_intro(original))
        }
    };

    let written = body.trim_end();
    if written.is_empty() {
        rest
    } else {
        format!("{written}\n\n{rest}")
    }
}

/// The person's words, then the original, forwarded or quoted, as HTML.
/// The original's HTML goes in as the sender wrote it; everything else is
/// escaped text.
fn carried_html(body: &str, original: &CarriedOriginal) -> String {
    let content = original.html.as_deref().map_or_else(
        || {
            format!(
                "<div style=\"white-space:pre-wrap\">{}</div>",
                escape_html(&original.text)
            )
        },
        |html| html_body(html).to_owned(),
    );
    let written = text_as_html(body.trim_end());

    match original.style {
        OriginalStyle::Forward => {
            let intro = forwarded_intro(original)
                .iter()
                .map(|line| escape_html(line))
                .collect::<Vec<_>>()
                .join("<br>\n");

            format!(
                "<div dir=\"ltr\">{written}</div><br>\n\
                 <div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">{intro}<br></div><br><br>\n\
                 {content}\n</div>\n"
            )
        }
        OriginalStyle::Quote => format!(
            "<div dir=\"ltr\">{written}</div><br>\n\
             <div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">{intro}<br></div>\n\
             <blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\">\n\
             {content}\n</blockquote></div>\n",
            intro = escape_html(&quote_intro(original)),
        ),
    }
}

/// A text part: its headers and its content in base64.
fn text_part(mime_type: &str, text: &str) -> String {
    format!(
        "Content-Type: {mime_type}; charset=\"UTF-8\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         {}\r\n",
        base64_lines(text.as_bytes())
    )
}

/// The `filename` parameter of a `Content-Disposition` header, RFC 2231
/// encoded: every byte outside the plain set is written `%XX`, and a long
/// name is split over several lines. Nothing in it can end the header.
fn filename_parameter(filename: &str) -> String {
    let mut chunks = vec![String::new()];

    for byte in filename.bytes() {
        let plain = byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte);

        if chunks
            .last()
            .is_some_and(|chunk| chunk.len() >= FILENAME_CHUNK_CHARS)
        {
            chunks.push(String::new());
        }

        if let Some(chunk) = chunks.last_mut() {
            if plain {
                chunk.push(char::from(byte));
            } else {
                chunk.push_str(&format!("%{byte:02X}"));
            }
        }
    }

    if chunks.len() == 1 {
        return format!("filename*=UTF-8''{}", chunks[0]);
    }

    chunks
        .iter()
        .enumerate()
        .map(|(index, chunk)| {
            if index == 0 {
                format!("filename*0*=UTF-8''{chunk}")
            } else {
                format!("filename*{index}*={chunk}")
            }
        })
        .collect::<Vec<_>>()
        .join(";\r\n ")
}

/// A picture or file of a forward: its headers, all built from an
/// [`Attachment`], and its bytes in base64.
fn attachment_part(attachment: &Attachment) -> String {
    let (disposition, content_id) = match attachment.content_id() {
        Some(id) => ("inline", format!("Content-ID: <{id}>\r\n")),
        None => ("attachment", String::new()),
    };

    format!(
        "Content-Type: {content_type}\r\n\
         Content-Transfer-Encoding: base64\r\n\
         {content_id}\
         Content-Disposition: {disposition};\r\n {filename}\r\n\
         \r\n\
         {data}\r\n",
        content_type = attachment.content_type(),
        filename = filename_parameter(attachment.filename()),
        data = base64_lines(attachment.data()),
    )
}

/// The body of an answer carrying its original (a forward or a quoting
/// reply), from its `Content-Type` on: the text and HTML versions, with the
/// pictures the HTML shows beside them, then the attachments.
fn carried_mime(body: &str, original: &CarriedOriginal) -> String {
    let (inline, attached): (Vec<&Attachment>, Vec<&Attachment>) = original
        .attachments()
        .iter()
        .partition(|attachment| attachment.content_id().is_some());

    let mut mime = format!(
        "Content-Type: multipart/mixed; boundary=\"{MIXED_BOUNDARY}\"\r\n\
         \r\n\
         --{MIXED_BOUNDARY}\r\n\
         Content-Type: multipart/related; boundary=\"{RELATED_BOUNDARY}\"\r\n\
         \r\n\
         --{RELATED_BOUNDARY}\r\n\
         Content-Type: multipart/alternative; boundary=\"{ALTERNATIVE_BOUNDARY}\"\r\n\
         \r\n\
         --{ALTERNATIVE_BOUNDARY}\r\n\
         {text}\
         --{ALTERNATIVE_BOUNDARY}\r\n\
         {html}\
         --{ALTERNATIVE_BOUNDARY}--\r\n",
        text = text_part("text/plain", &carried_text(body, original)),
        html = text_part("text/html", &carried_html(body, original)),
    );

    for attachment in inline {
        mime.push_str(&format!("--{RELATED_BOUNDARY}\r\n"));
        mime.push_str(&attachment_part(attachment));
    }
    mime.push_str(&format!("--{RELATED_BOUNDARY}--\r\n"));

    for attachment in attached {
        mime.push_str(&format!("--{MIXED_BOUNDARY}\r\n"));
        mime.push_str(&attachment_part(attachment));
    }
    mime.push_str(&format!("--{MIXED_BOUNDARY}--\r\n"));

    mime
}

/// The `Subject` header's value. ASCII goes as it is; anything else is
/// sent as RFC 2047 encoded words, folded so no line grows too long.
fn encoded_subject(subject: &str) -> String {
    if subject.is_ascii() {
        return subject.to_owned();
    }

    let mut words = Vec::new();
    let mut chunk = String::new();

    // An encoded word must hold whole characters, so split between them.
    for character in subject.chars() {
        if chunk.len() + character.len_utf8() > ENCODED_WORD_BYTES {
            words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&chunk)));
            chunk.clear();
        }

        chunk.push(character);
    }

    words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&chunk)));
    words.join("\r\n ")
}

/// The body of a `messages.send` request: the message, and for an answer
/// the conversation Gmail files it in.
fn send_request(email: &OutgoingEmail) -> serde_json::Value {
    let raw = URL_SAFE.encode(rfc5322(email));

    match email.thread() {
        Some(thread) => serde_json::json!({ "raw": raw, "threadId": thread.thread_id() }),
        None => serde_json::json!({ "raw": raw }),
    }
}

/// `In-Reply-To` and `References` for an answer, each ending in a line
/// break; empty for a new message. Every id comes from a
/// [`ReplyThread`](emails_core::models::ReplyThread),
/// which holds only single tokens with no spaces or line breaks.
fn thread_headers(email: &OutgoingEmail) -> String {
    let Some(thread) = email.thread() else {
        return String::new();
    };

    let mut headers = String::new();

    if let Some(id) = thread.in_reply_to() {
        headers.push_str(&format!("In-Reply-To: {id}\r\n"));
    }

    if !thread.references().is_empty() {
        // One id per line keeps a long list under the line limit.
        headers.push_str(&format!(
            "References: {}\r\n",
            thread.references().join("\r\n ")
        ));
    }

    headers
}

/// The message as RFC 5322 text, ready for `messages.send`.
///
/// Only `To`, `Subject`, for an answer `In-Reply-To` and `References`, and
/// the MIME headers are written; Gmail adds `From`, `Date` and `Message-ID`
/// itself. Every value comes from an [`OutgoingEmail`] or, for a forward's
/// pictures and attachments, an [`Attachment`], which guarantee none
/// contains a line break, so none can start a header of its own.
fn rfc5322(email: &OutgoingEmail) -> String {
    let content = match email.carried() {
        Some(original) => carried_mime(email.body(), original),
        None => text_part("text/plain", email.body()),
    };

    format!(
        "To: {to}\r\n\
         Subject: {subject}\r\n\
         {thread}\
         MIME-Version: 1.0\r\n\
         {content}",
        // One address per line keeps a long list under the line limit.
        to = email.to().join(",\r\n "),
        subject = encoded_subject(email.subject()),
        thread = thread_headers(email),
    )
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

/// Text as it will be stored. PostgreSQL text cannot hold NUL, and no
/// header or snippet legitimately contains one.
fn storable(text: &str) -> String {
    text.replace('\0', "")
}

/// Translate Gmail's message into the domain's email. `None` when Gmail
/// gave no usable received date, which every list needs to sort by.
fn email_from_message(message: Message) -> Option<FetchedEmail> {
    let received_at = message
        .internal_date
        .as_deref()
        .and_then(|millis| millis.parse::<i64>().ok())
        .and_then(DateTime::from_timestamp_millis)?;

    let header = |name: &str| {
        message
            .payload
            .as_ref()
            .map_or("", |payload| payload.header(name))
    };

    let from = storable(header("From"));

    Some(FetchedEmail {
        sender: Sender::parse(&from),
        subject: storable(header("Subject")),
        snippet: storable(&html_escape::decode_html_entities(&message.snippet)),
        unread: message
            .label_ids
            .iter()
            .any(|label| label == Mark::Unread.label()),
        recipients: storable(header("To")),
        labels: message
            .label_ids
            .iter()
            .filter(|label| is_kept_label(label))
            .cloned()
            .collect(),
        provider_id: message.id,
        thread_id: message.thread_id,
        received_at,
    })
}

impl MailProvider for GmailMailProvider {
    async fn mailbox_position(
        &self,
        access: &MailAccessToken,
    ) -> Result<MailboxPosition, MailError> {
        let profile: Profile = self
            .get_json(access, &format!("{}/profile", self.user_url()), &[])
            .await?;

        Ok(MailboxPosition {
            history_id: profile.history_id,
            inbox_total: profile.messages_total,
        })
    }

    async fn mailbox_page(
        &self,
        access: &MailAccessToken,
        page_token: Option<&str>,
        size: u32,
    ) -> Result<MailboxPage, MailError> {
        let size = size.to_string();
        // Every folder: spam and trash are left out unless asked for.
        let mut query = vec![("includeSpamTrash", "true"), ("maxResults", size.as_str())];

        if let Some(page_token) = page_token {
            query.push(("pageToken", page_token));
        }

        let list: MessageList = self.get_json(access, &self.messages_url(), &query).await?;

        Ok(MailboxPage {
            ids: list
                .messages
                .into_iter()
                .map(|message| message.id)
                .collect(),
            next_page_token: list.next_page_token,
        })
    }

    async fn changes_since(
        &self,
        access: &MailAccessToken,
        history_id: &str,
    ) -> Result<MailboxChanges, MailError> {
        let url = format!("{}/history", self.user_url());
        let mut message_ids: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut page_token: Option<String> = None;

        for _ in 0..MAX_HISTORY_PAGES {
            let mut query = vec![("startHistoryId", history_id)];

            if let Some(page_token) = &page_token {
                query.push(("pageToken", page_token));
            }

            let response = self
                .send_retrying(|| {
                    self.http
                        .get(&url)
                        .bearer_auth(access.expose())
                        .query(&query)
                })
                .await?;

            // Gmail answers 404 for a position older than the history it
            // keeps.
            if response.status() == StatusCode::NOT_FOUND {
                return Err(MailError::HistoryExpired);
            }

            let page: HistoryList = accepted(response)
                .await?
                .json()
                .await
                .map_err(unavailable)?;

            for message in page.history.into_iter().flat_map(|record| record.messages) {
                if seen.insert(message.id.clone()) {
                    message_ids.push(message.id);
                }
            }

            match page.next_page_token {
                Some(next) => page_token = Some(next),
                None => {
                    return Ok(MailboxChanges {
                        message_ids,
                        history_id: page.history_id,
                    });
                }
            }
        }

        // More changes than a check should read (thousands): reading the
        // inbox afresh is cheaper, and it skips messages already stored.
        tracing::info!("the change log is too long to read; importing afresh");
        Err(MailError::HistoryExpired)
    }

    async fn mailbox_messages(
        &self,
        access: &MailAccessToken,
        ids: &[String],
    ) -> Result<MessageLookup, MailError> {
        // Each read starts in its own turn, evenly spaced: no burst.
        let fetched: Vec<_> = futures_util::stream::iter(ids.iter().cloned())
            .map(|id| async move {
                let (message, limited) = self.fetch_message_paced(access, &id).await;
                (id, message, limited)
            })
            .buffered(FETCH_CONCURRENCY)
            .collect()
            .await;

        // Gmail pushed back during this page: read the next one more slowly.
        // Once per page, however many reads it refused.
        let pushed_back = fetched.iter().any(|(_, _, limited)| *limited);
        if pushed_back {
            self.slow_down();
            tracing::info!(
                messages_per_second = self.messages_per_second(),
                "Gmail rate-limited some reads; reading more slowly"
            );
        }

        // A read still refused after its retries: wait out the minute.
        if fetched
            .iter()
            .any(|(_, result, _)| matches!(result, Err(MailError::RateLimited)))
        {
            tracing::info!("Gmail's per-minute limit was reached");
            return Err(MailError::RateLimited);
        }

        let mut lookup = MessageLookup::default();

        for (id, result, _) in fetched {
            // `None`: Gmail no longer has it, so it was deleted for good.
            // Archived or moved mail is still found, with its new labels.
            match result?.map(email_from_message) {
                Some(Some(email)) => lookup.found.push(email),
                // Lists need a date to sort by; one without is not kept.
                Some(None) => tracing::warn!("skipped a message without a usable date"),
                None => lookup.absent.push(id),
            }
        }

        // A clean page earns a step back up toward the most allowed.
        if !pushed_back {
            self.speed_up();
        }
        Ok(lookup)
    }

    async fn labels(&self, access: &MailAccessToken) -> Result<Vec<UserLabel>, MailError> {
        let list: LabelList = self
            .get_json(access, &format!("{}/labels", self.user_url()), &[])
            .await?;

        Ok(list
            .labels
            .into_iter()
            // The person's own labels that Gmail shows in its list.
            .filter(|label| label.kind == "user" && is_user_label_id(&label.id))
            .filter(|label| label.label_list_visibility.as_deref() != Some("labelHide"))
            .map(|label| UserLabel {
                id: label.id,
                name: storable(&label.name),
            })
            .collect())
    }

    async fn message_content(
        &self,
        access: &MailAccessToken,
        provider_id: &str,
    ) -> Result<MessageContent, MailError> {
        let response = self
            .http
            .get(format!("{}/{provider_id}", self.messages_url()))
            .bearer_auth(access.expose())
            .query(&[("format", "full")])
            .send()
            .await
            .map_err(unavailable)?;

        let message: Message = accepted(response)
            .await?
            .json()
            .await
            .map_err(unavailable)?;

        let Some(payload) = message.payload else {
            return Ok(MessageContent {
                to: String::new(),
                text: String::new(),
                html: None,
                thread: ThreadHeaders {
                    thread_id: message.thread_id,
                    ..ThreadHeaders::default()
                },
            });
        };

        Ok(MessageContent {
            to: payload.header("To").to_owned(),
            text: readable_text(&payload),
            // Handed on exactly as the sender wrote it. Making it safe is
            // the service's job, not this adapter's.
            html: payload.find_inline("text/html").and_then(Payload::text),
            // As written too: `ReplyThread::new` decides what of it is used.
            thread: ThreadHeaders {
                thread_id: message.thread_id,
                message_id: payload.header("Message-ID").to_owned(),
                references: payload.header("References").to_owned(),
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
        let message: Message = self
            .get_json(
                access,
                &format!("{}/{provider_id}", self.messages_url()),
                &[("format", "full")],
            )
            .await?;

        let Some(payload) = message.payload else {
            return Ok(Vec::new());
        };

        let body: Vec<&Payload> = ["text/plain", "text/html"]
            .into_iter()
            .filter_map(|mime_type| payload.find_inline(mime_type))
            .collect();
        let mut found = Vec::new();
        file_parts(&payload, &body, &mut found);
        if inline_only {
            found.retain(|part| is_inline(part));
        }

        // Refused before anything is downloaded.
        let announced: usize = found
            .iter()
            .filter_map(|part| part.body.as_ref())
            .map(|bytes| bytes.size)
            .sum();
        if announced > max_bytes {
            return Err(MailError::TooLarge);
        }

        let mut parts = Vec::with_capacity(found.len());
        let mut total = 0_usize;

        for part in found {
            let Some(bytes) = part.body.as_ref() else {
                continue;
            };

            let data = match (&bytes.data, &bytes.attachment_id) {
                (Some(data), _) => decode_base64url(data),
                (None, Some(id)) if is_attachment_id(id) => {
                    let url = format!("{}/{provider_id}/attachments/{id}", self.messages_url());
                    let response = self
                        .send_retrying(|| {
                            self.http
                                .get(&url)
                                .bearer_auth(access.expose())
                                .timeout(TRANSFER_TIMEOUT)
                        })
                        .await?;
                    let attachment: AttachmentData = accepted(response)
                        .await?
                        .json()
                        .await
                        .map_err(unavailable)?;
                    decode_base64url(&attachment.data)
                }
                _ => None,
            };

            // A part whose bytes cannot be read is left out, not sent broken.
            let Some(data) = data else {
                continue;
            };

            total += data.len();
            if total > max_bytes {
                return Err(MailError::TooLarge);
            }

            parts.push(MessagePart {
                mime_type: part.mime_type.clone(),
                filename: part.filename.clone(),
                content_id: part.header("Content-ID").to_owned(),
                inline: is_inline(part),
                data,
            });
        }

        Ok(parts)
    }

    async fn set_mark(
        &self,
        access: &MailAccessToken,
        provider_ids: &[String],
        mark: Mark,
        on: bool,
    ) -> Result<(), MailError> {
        let url = format!("{}/batchModify", self.messages_url());
        let label = [mark.label()];
        let body = if on {
            serde_json::json!({
                "ids": provider_ids,
                "addLabelIds": label,
                "removeLabelIds": mark.replaces(),
            })
        } else {
            serde_json::json!({ "ids": provider_ids, "removeLabelIds": label })
        };

        // Safe to repeat: the second time there is nothing left to change.
        let response = self
            .send_retrying(|| {
                self.http
                    .post(&url)
                    .bearer_auth(access.expose())
                    .json(&body)
            })
            .await?;

        accepted(response).await?;

        Ok(())
    }

    async fn send(&self, access: &MailAccessToken, email: &OutgoingEmail) -> Result<(), MailError> {
        let request = if email.carried().is_some() {
            // A forward can be 25 MB: more than `messages.send` takes as
            // JSON, so it goes through the upload endpoint, the message
            // beside its metadata.
            let metadata = match email.thread() {
                Some(thread) => serde_json::json!({ "threadId": thread.thread_id() }),
                None => serde_json::json!({}),
            };
            let body = format!(
                "--{UPLOAD_BOUNDARY}\r\n\
                 Content-Type: application/json; charset=UTF-8\r\n\
                 \r\n\
                 {metadata}\r\n\
                 --{UPLOAD_BOUNDARY}\r\n\
                 Content-Type: message/rfc822\r\n\
                 \r\n\
                 {message}\r\n\
                 --{UPLOAD_BOUNDARY}--\r\n",
                message = rfc5322(email),
            );

            self.http
                .post(format!(
                    "{}/upload/gmail/v1/users/me/messages/send",
                    self.base_url
                ))
                .query(&[("uploadType", "multipart")])
                .header(
                    reqwest::header::CONTENT_TYPE,
                    format!("multipart/related; boundary=\"{UPLOAD_BOUNDARY}\""),
                )
                .timeout(TRANSFER_TIMEOUT)
                .body(body)
        } else {
            self.http
                .post(format!("{}/send", self.messages_url()))
                .json(&send_request(email))
        };

        let response = request
            .bearer_auth(access.expose())
            .send()
            .await
            .map_err(unavailable)?;

        accepted(response).await?;

        Ok(())
    }

    async fn revoke(&self, access: &MailAccessToken) -> Result<(), MailError> {
        // The token goes in the body, never in the address, where a proxy
        // or a log could keep it.
        let response = self
            .http
            .post(&self.revoke_url)
            .form(&[("token", access.expose())])
            .send()
            .await
            .map_err(unavailable)?;

        if response.status().is_success() {
            return Ok(());
        }

        // An expired or already withdrawn token answers 400: nothing is
        // left for this key to withdraw.
        Err(MailError::Rejected(format!(
            "Google did not withdraw the permission ({})",
            response.status()
        )))
    }
}
