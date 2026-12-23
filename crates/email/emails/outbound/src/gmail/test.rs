use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    routing::{get, post},
};
use chrono::{TimeZone, Utc};
use emails_core::models::{CarriedOriginal, OriginalStyle, ReplyThread};
use serde_json::{Value, json};

use super::*;

/// A stand-in for the Gmail API.
#[derive(Clone, Default)]
struct FakeGmail {
    /// What `messages.list` answers.
    list: Arc<Mutex<(u16, Value)>>,
    /// What `messages.get` answers per id; an unknown id is a 404.
    messages: Arc<Mutex<HashMap<String, Value>>>,
    /// Every `(path, query, authorization header)` received.
    requests: Arc<Mutex<Vec<(String, String, String)>>>,
    /// How many more `messages.list` calls are refused, and with which
    /// status, before the real answer.
    refused_lists: Arc<Mutex<(u32, u16)>>,
    /// When set, `messages.get` answers the way Gmail does once the
    /// per-user quota is used up: 403 with a rate-limit reason.
    quota_used_up: Arc<Mutex<bool>>,
    /// What `users.getProfile` answers.
    profile: Arc<Mutex<(u16, Value)>>,
    /// What `history.list` answers, keyed by the `pageToken` asked for
    /// (`""` for the first page).
    history: Arc<Mutex<HashMap<String, (u16, Value)>>>,
    /// What `labels.list` answers.
    labels: Arc<Mutex<Value>>,
    /// What `messages.send` answers; the default is success.
    send_answer: Arc<Mutex<Option<(u16, Value)>>>,
    /// Every message `messages.send` was given, decoded to RFC 5322 text.
    sent: Arc<Mutex<Vec<String>>>,
    /// The `threadId` of every `messages.send` request, if it had one.
    sent_thread_ids: Arc<Mutex<Vec<Option<String>>>>,
    /// Every body `messages.batchModify` was given.
    modified: Arc<Mutex<Vec<Value>>>,
    /// Every revocation: its content type and form body.
    revocations: Arc<Mutex<Vec<(String, String)>>>,
    /// Whether revocations are refused, as Google refuses an expired token.
    refuse_revocations: Arc<Mutex<bool>>,
    /// How many more `messages.get` calls are refused with a rate limit
    /// before the real answer.
    rate_limited_reads: Arc<Mutex<u32>>,
    /// When each `messages.get` call arrived.
    read_times: Arc<Mutex<Vec<std::time::Instant>>>,
    /// What `messages.attachments.get` answers, by attachment id.
    attachments: Arc<Mutex<HashMap<String, Value>>>,
    /// Every request body the upload endpoint received, whole.
    uploads: Arc<Mutex<Vec<String>>>,
}

impl FakeGmail {
    fn record(&self, path: &str, query: Option<String>, headers: &HeaderMap) {
        let authorization = headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();

        if let Ok(mut requests) = self.requests.lock() {
            requests.push((path.to_owned(), query.unwrap_or_default(), authorization));
        }
    }
}

async fn list_messages(
    State(fake): State<FakeGmail>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    fake.record("list", query, &headers);

    if let Ok(mut refused) = fake.refused_lists.lock()
        && refused.0 > 0
    {
        refused.0 -= 1;
        return (
            StatusCode::from_u16(refused.1).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(json!({ "error": { "message": "Try again later" } })),
        );
    }

    let (status, body) = fake
        .list
        .lock()
        .map(|answer| answer.clone())
        .unwrap_or((500, Value::Null));

    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(body),
    )
}

async fn get_message(
    State(fake): State<FakeGmail>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    fake.record(&format!("get {id}"), query, &headers);

    if let Ok(mut times) = fake.read_times.lock() {
        times.push(std::time::Instant::now());
    }

    if fake.quota_used_up.lock().is_ok_and(|used_up| *used_up) {
        return (StatusCode::FORBIDDEN, Json(quota_exceeded()));
    }

    if let Ok(mut refusals) = fake.rate_limited_reads.lock()
        && *refusals > 0
    {
        *refusals -= 1;
        return (StatusCode::FORBIDDEN, Json(quota_exceeded()));
    }

    let message = fake
        .messages
        .lock()
        .ok()
        .and_then(|messages| messages.get(&id).cloned());

    match message {
        Some(message) => (StatusCode::OK, Json(message)),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "Requested entity was not found." } })),
        ),
    }
}

/// What Gmail answers once a user's per-minute quota is used up.
fn quota_exceeded() -> Value {
    json!({
        "error": {
            "code": 403,
            "message": "Quota exceeded for quota metric 'Total Query Cost' and limit 'Units per minute per user' of service 'gmail.googleapis.com'.",
            "errors": [{
                "message": "Quota exceeded for quota metric 'Total Query Cost'.",
                "domain": "usageLimits",
                "reason": "rateLimitExceeded",
            }],
            "status": "PERMISSION_DENIED",
        }
    })
}

async fn get_profile(
    State(fake): State<FakeGmail>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    fake.record("profile", None, &headers);

    let (status, body) = fake
        .profile
        .lock()
        .map(|answer| answer.clone())
        .unwrap_or((500, Value::Null));

    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(body),
    )
}

async fn list_labels(State(fake): State<FakeGmail>, headers: HeaderMap) -> Json<Value> {
    fake.record("labels", None, &headers);
    Json(
        fake.labels
            .lock()
            .map(|answer| answer.clone())
            .unwrap_or(Value::Null),
    )
}

async fn list_history(
    State(fake): State<FakeGmail>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    let query = query.unwrap_or_default();
    fake.record("history", Some(query.clone()), &headers);

    let page_token = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("pageToken="))
        .unwrap_or_default()
        .to_owned();

    let answer = fake
        .history
        .lock()
        .ok()
        .and_then(|pages| pages.get(&page_token).cloned());

    match answer {
        Some((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(body),
        ),
        None => (StatusCode::INTERNAL_SERVER_ERROR, Json(Value::Null)),
    }
}

async fn send_message(
    State(fake): State<FakeGmail>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    fake.record("send", None, &headers);

    let raw = body["raw"].as_str().unwrap_or_default();
    let message = URL_SAFE
        .decode(raw)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| "<not base64url text>".to_owned());

    if let Ok(mut sent) = fake.sent.lock() {
        sent.push(message);
    }

    if let Ok(mut thread_ids) = fake.sent_thread_ids.lock() {
        thread_ids.push(body["threadId"].as_str().map(str::to_owned));
    }

    let answer = fake
        .send_answer
        .lock()
        .ok()
        .and_then(|answer| answer.clone());

    match answer {
        Some((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(body),
        ),
        None => (
            StatusCode::OK,
            Json(json!({ "id": "sent-1", "labelIds": ["SENT"] })),
        ),
    }
}

async fn modify_messages(
    State(fake): State<FakeGmail>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> StatusCode {
    fake.record("batchModify", None, &headers);
    if let Ok(mut modified) = fake.modified.lock() {
        modified.push(body);
    }
    StatusCode::NO_CONTENT
}

async fn get_attachment(
    State(fake): State<FakeGmail>,
    Path((id, attachment_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    fake.record(&format!("attachment {id}/{attachment_id}"), None, &headers);

    let attachment = fake
        .attachments
        .lock()
        .ok()
        .and_then(|attachments| attachments.get(&attachment_id).cloned());

    match attachment {
        Some(attachment) => (StatusCode::OK, Json(attachment)),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "gone" } })),
        ),
    }
}

async fn upload_message(
    State(fake): State<FakeGmail>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: String,
) -> (StatusCode, Json<Value>) {
    fake.record("upload", query, &headers);

    if let Ok(mut uploads) = fake.uploads.lock() {
        uploads.push(body);
    }

    (
        StatusCode::OK,
        Json(json!({ "id": "sent-2", "labelIds": ["SENT"] })),
    )
}

async fn revoke_token(
    State(fake): State<FakeGmail>,
    headers: HeaderMap,
    body: String,
) -> StatusCode {
    let content_type = headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    if let Ok(mut revocations) = fake.revocations.lock() {
        revocations.push((content_type, body));
    }
    if fake.refuse_revocations.lock().is_ok_and(|refuse| *refuse) {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    }
}

/// Start a fake Gmail holding `messages` (listed in that order) and a
/// provider pointed at it.
async fn gmail_with(messages: Vec<Value>) -> anyhow::Result<(GmailMailProvider, FakeGmail)> {
    let fake = FakeGmail::default();

    let refs: Vec<Value> = messages
        .iter()
        .map(|message| json!({ "id": message["id"], "threadId": message["threadId"] }))
        .collect();
    set(
        &fake.list,
        (
            200,
            json!({ "messages": refs, "resultSizeEstimate": refs.len() }),
        ),
    )?;

    let by_id = messages
        .into_iter()
        .filter_map(|message| Some((message["id"].as_str()?.to_owned(), message)))
        .collect();
    set(&fake.messages, by_id)?;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let app = Router::new()
        .route("/gmail/v1/users/me/profile", get(get_profile))
        .route("/gmail/v1/users/me/history", get(list_history))
        .route("/gmail/v1/users/me/labels", get(list_labels))
        .route("/gmail/v1/users/me/messages", get(list_messages))
        .route("/gmail/v1/users/me/messages/send", post(send_message))
        .route(
            "/gmail/v1/users/me/messages/batchModify",
            post(modify_messages),
        )
        .route("/gmail/v1/users/me/messages/{id}", get(get_message))
        .route(
            "/gmail/v1/users/me/messages/{id}/attachments/{attachment_id}",
            get(get_attachment),
        )
        .route(
            "/upload/gmail/v1/users/me/messages/send",
            post(upload_message),
        )
        .route("/revoke", post(revoke_token))
        .with_state(fake.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut provider = GmailMailProvider::with_base_url(&format!("http://{address}"))?;
    // Retried reads wait a moment, not the real second, so tests stay quick.
    provider.rate_limit_backoff = Duration::from_millis(10);

    Ok((provider, fake))
}

fn set<T>(slot: &Mutex<T>, value: T) -> anyhow::Result<()> {
    *slot
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))? = value;
    Ok(())
}

fn message(id: &str, from: &str, subject: &str, millis: i64) -> Value {
    json!({
        "id": id,
        "threadId": format!("thread-{id}"),
        // `Label_7` is a label the person made, kept by id; `CHAT` is a
        // system label no folder uses, dropped.
        "labelIds": ["INBOX", "UNREAD", "CATEGORY_UPDATES", "Label_7", "CHAT"],
        "snippet": format!("Preview of {subject}"),
        "internalDate": millis.to_string(),
        "payload": {
            "headers": [
                { "name": "From", "value": from },
                { "name": "To", "value": "me@example.com" },
                { "name": "Subject", "value": subject },
            ],
        },
    })
}

fn token() -> MailAccessToken {
    MailAccessToken::new("ya29.mail-access")
}

/// Read the first inbox page the way an import does: list it, then look
/// each message up.
async fn read_inbox(provider: &GmailMailProvider) -> Result<Vec<FetchedEmail>, MailError> {
    let page = provider.mailbox_page(&token(), None, 100).await?;
    Ok(provider.mailbox_messages(&token(), &page.ids).await?.found)
}

fn requests(fake: &FakeGmail) -> anyhow::Result<Vec<(String, String, String)>> {
    Ok(fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone())
}

// ---- Importing -----------------------------------------------------------------

#[tokio::test]
async fn the_position_is_the_profiles_history_id_and_the_mailboxs_size() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.profile,
        (
            200,
            json!({ "emailAddress": "ada@example.com", "historyId": "98765", "messagesTotal": 4321 }),
        ),
    )?;

    let position = provider.mailbox_position(&token()).await?;

    assert_eq!(
        position,
        MailboxPosition {
            history_id: "98765".to_owned(),
            inbox_total: Some(4321),
        }
    );
    let paths: Vec<String> = requests(&fake)?
        .into_iter()
        .map(|(path, ..)| path)
        .collect();
    // The whole mailbox's size, in the same answer: no second call.
    assert_eq!(paths, ["profile"]);
    Ok(())
}

#[tokio::test]
async fn a_page_passes_its_token_and_says_where_the_next_starts() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.list,
        (
            200,
            json!({ "messages": [{ "id": "m3" }, { "id": "m2" }], "nextPageToken": "next-1" }),
        ),
    )?;

    let page = provider.mailbox_page(&token(), Some("page-0"), 2).await?;

    assert_eq!(
        page,
        MailboxPage {
            ids: vec!["m3".to_owned(), "m2".to_owned()],
            next_page_token: Some("next-1".to_owned()),
        }
    );
    assert_eq!(
        requests(&fake)?[0].1,
        "includeSpamTrash=true&maxResults=2&pageToken=page-0"
    );
    Ok(())
}

#[tokio::test]
async fn the_change_log_is_read_across_pages_each_message_once() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.history,
        HashMap::from([
            (
                String::new(),
                (
                    200,
                    json!({
                        "history": [
                            { "id": "11", "messages": [{ "id": "a" }], "messagesAdded": [] },
                            { "id": "12", "messages": [{ "id": "b" }, { "id": "a" }] },
                        ],
                        "historyId": "13",
                        "nextPageToken": "h2",
                    }),
                ),
            ),
            (
                "h2".to_owned(),
                (
                    200,
                    json!({
                        "history": [{ "id": "13", "messages": [{ "id": "c" }] }],
                        "historyId": "13",
                    }),
                ),
            ),
        ]),
    )?;

    let changes = provider.changes_since(&token(), "10").await?;

    assert_eq!(
        changes,
        MailboxChanges {
            message_ids: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            history_id: "13".to_owned(),
        }
    );
    let queries: Vec<String> = requests(&fake)?
        .into_iter()
        .map(|(_, query, _)| query)
        .collect();
    assert_eq!(
        queries,
        ["startHistoryId=10", "startHistoryId=10&pageToken=h2"]
    );
    Ok(())
}

#[tokio::test]
async fn no_changes_is_an_empty_list_at_the_current_position() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.history,
        HashMap::from([(String::new(), (200, json!({ "historyId": "10" })))]),
    )?;

    let changes = provider.changes_since(&token(), "10").await?;

    assert!(changes.message_ids.is_empty());
    assert_eq!(changes.history_id, "10");
    Ok(())
}

#[tokio::test]
async fn a_position_gmail_has_forgotten_is_history_expired() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.history,
        HashMap::from([(
            String::new(),
            (
                404,
                json!({ "error": { "message": "Requested entity was not found." } }),
            ),
        )]),
    )?;

    let result = provider.changes_since(&token(), "1").await;

    assert!(matches!(result, Err(MailError::HistoryExpired)));
    Ok(())
}

#[tokio::test]
async fn a_lookup_finds_mail_in_any_folder_and_only_deleted_mail_is_absent() -> anyhow::Result<()> {
    let mut archived = message("archived", "ada@example.com", "Filed", 1_800_000_000_000);
    archived["labelIds"] = json!(["UNREAD"]);
    let mut sent = message("sent", "me@example.com", "My reply", 1_800_000_000_000);
    sent["labelIds"] = json!(["SENT"]);
    let (provider, _fake) = gmail_with(vec![
        message("inbox", "ada@example.com", "Here", 1_800_000_000_000),
        archived,
        sent,
    ])
    .await?;

    let ids = ["inbox", "archived", "sent", "deleted"].map(str::to_owned);
    let lookup = provider.mailbox_messages(&token(), &ids).await?;

    let found: Vec<(&str, &[String])> = lookup
        .found
        .iter()
        .map(|email| (email.provider_id.as_str(), email.labels.as_slice()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "inbox",
                &["INBOX", "UNREAD", "CATEGORY_UPDATES", "Label_7"].map(String::from)[..]
            ),
            ("archived", &["UNREAD"].map(String::from)[..]),
            ("sent", &["SENT"].map(String::from)[..]),
        ]
    );
    assert_eq!(lookup.absent, ["deleted"]);
    Ok(())
}

#[tokio::test]
async fn a_call_gmail_fails_on_its_side_is_retried_until_it_goes_through() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message(
        "m1",
        "ada@example.com",
        "Hi",
        1_800_000_000_000,
    )])
    .await?;
    set(&fake.refused_lists, (2, 503))?;

    let page = provider.mailbox_page(&token(), None, 100).await?;

    assert_eq!(page.ids, ["m1"]);
    assert_eq!(requests(&fake)?.len(), 3, "two failures, then the answer");
    Ok(())
}

#[tokio::test]
async fn too_many_requests_is_rate_limited_and_not_retried() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(&fake.refused_lists, (1, 429))?;

    let result = provider.mailbox_page(&token(), None, 100).await;

    assert!(matches!(result, Err(MailError::RateLimited)));
    // Retrying within the minute would only spend more of its quota.
    assert_eq!(requests(&fake)?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_used_up_quota_is_rate_limited_and_slows_the_reads_down() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message(
        "m1",
        "ada@example.com",
        "Hi",
        1_800_000_000_000,
    )])
    .await?;
    let ids = ["m1".to_owned()];
    assert_eq!(provider.messages_per_second(), MAX_MESSAGES_PER_SECOND);

    set(&fake.quota_used_up, true)?;
    let result = provider.mailbox_messages(&token(), &ids).await;

    assert!(matches!(result, Err(MailError::RateLimited)));
    assert_eq!(provider.messages_per_second(), MAX_MESSAGES_PER_SECOND / 2);

    // Each batch that goes through raises the pace a step again.
    set(&fake.quota_used_up, false)?;
    provider.mailbox_messages(&token(), &ids).await?;
    assert_eq!(
        provider.messages_per_second(),
        MAX_MESSAGES_PER_SECOND / 2 + 1
    );
    Ok(())
}

#[tokio::test]
async fn the_pace_never_drops_below_the_floor() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message(
        "m1",
        "ada@example.com",
        "Hi",
        1_800_000_000_000,
    )])
    .await?;
    set(&fake.quota_used_up, true)?;

    for _ in 0..10 {
        let _ = provider
            .mailbox_messages(&token(), &["m1".to_owned()])
            .await;
    }

    assert_eq!(provider.messages_per_second(), MIN_MESSAGES_PER_SECOND);
    Ok(())
}

#[tokio::test]
async fn reads_are_spaced_evenly_at_the_read_rate_never_in_a_burst() -> anyhow::Result<()> {
    let messages: Vec<Value> = (0..8)
        .map(|n| message(&format!("m{n}"), "ada@example.com", "Hi", 1_800_000_000_000))
        .collect();
    let (provider, fake) = gmail_with(messages).await?;
    let ids: Vec<String> = (0..8).map(|n| format!("m{n}")).collect();

    provider.mailbox_messages(&token(), &ids).await?;

    // At the most allowed, one read every 1/MAX_MESSAGES_PER_SECOND (25 ms
    // at 40 a second), the first at once. Arrival times jitter by a few
    // milliseconds under load, so the check is on runs of reads: any four
    // in a row span at least two gaps' worth, and the eight span most of
    // seven. A burst lands within a millisecond or two and fails both.
    let times = fake
        .read_times
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    assert_eq!(times.len(), 8);
    let gap = Duration::from_secs_f64(1.0 / f64::from(MAX_MESSAGES_PER_SECOND));
    let span = times[7].duration_since(times[0]);
    assert!(span >= gap * 7 * 4 / 5, "eight reads in {span:?}");
    for run in times.windows(4) {
        let run_span = run[3].duration_since(run[0]);
        assert!(run_span >= gap * 2, "four reads in {run_span:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_rate_limited_read_is_retried_alone_and_the_page_is_kept() -> anyhow::Result<()> {
    let messages: Vec<Value> = (0..4)
        .map(|n| message(&format!("m{n}"), "ada@example.com", "Hi", 1_800_000_000_000))
        .collect();
    let (provider, fake) = gmail_with(messages).await?;
    let ids: Vec<String> = (0..4).map(|n| format!("m{n}")).collect();
    set(&fake.rate_limited_reads, 1)?;

    let lookup = provider.mailbox_messages(&token(), &ids).await?;

    // Every message is there, and only the refused read was made twice.
    assert_eq!(lookup.found.len(), 4);
    let reads = requests(&fake)?
        .iter()
        .filter(|(path, _, _)| path.starts_with("get "))
        .count();
    assert_eq!(reads, 5);
    // Gmail pushed back, so the next page is read more slowly.
    assert_eq!(provider.messages_per_second(), MAX_MESSAGES_PER_SECOND / 2);
    Ok(())
}

#[tokio::test]
async fn a_read_still_refused_after_its_retries_gives_the_page_up() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message(
        "m1",
        "ada@example.com",
        "Hi",
        1_800_000_000_000,
    )])
    .await?;
    set(&fake.rate_limited_reads, MAX_RATE_LIMIT_RETRIES + 1)?;

    let result = provider
        .mailbox_messages(&token(), &["m1".to_owned()])
        .await;

    assert!(matches!(result, Err(MailError::RateLimited)));
    assert_eq!(
        u32::try_from(requests(&fake)?.len())?,
        MAX_RATE_LIMIT_RETRIES + 1
    );
    Ok(())
}

#[tokio::test]
async fn the_inbox_is_read_as_emails_in_gmails_order() -> anyhow::Result<()> {
    let (provider, _fake) = gmail_with(vec![
        message(
            "m2",
            "\"Grace Hopper\" <grace@example.com>",
            "Second",
            1_800_000_060_000,
        ),
        message("m1", "ada@example.com", "First", 1_800_000_000_000),
    ])
    .await?;

    let emails = read_inbox(&provider).await?;

    assert_eq!(
        emails,
        vec![
            FetchedEmail {
                provider_id: "m2".to_owned(),
                thread_id: "thread-m2".to_owned(),
                sender: Sender {
                    name: "Grace Hopper".to_owned(),
                    address: "grace@example.com".to_owned(),
                },
                subject: "Second".to_owned(),
                snippet: "Preview of Second".to_owned(),
                received_at: Utc
                    .timestamp_opt(1_800_000_060, 0)
                    .single()
                    .ok_or_else(|| anyhow::anyhow!("valid timestamp"))?,
                unread: true,
                recipients: "me@example.com".to_owned(),
                // Gmail's folder labels and the person's own label's id.
                labels: ["INBOX", "UNREAD", "CATEGORY_UPDATES", "Label_7"]
                    .map(String::from)
                    .to_vec(),
            },
            FetchedEmail {
                provider_id: "m1".to_owned(),
                thread_id: "thread-m1".to_owned(),
                sender: Sender {
                    name: String::new(),
                    address: "ada@example.com".to_owned(),
                },
                subject: "First".to_owned(),
                snippet: "Preview of First".to_owned(),
                received_at: Utc
                    .timestamp_opt(1_800_000_000, 0)
                    .single()
                    .ok_or_else(|| anyhow::anyhow!("valid timestamp"))?,
                unread: true,
                recipients: "me@example.com".to_owned(),
                // Gmail's folder labels and the person's own label's id.
                labels: ["INBOX", "UNREAD", "CATEGORY_UPDATES", "Label_7"]
                    .map(String::from)
                    .to_vec(),
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn requests_carry_the_token_and_ask_only_for_metadata_from_every_folder() -> anyhow::Result<()>
{
    let (provider, fake) = gmail_with(vec![message(
        "m1",
        "ada@example.com",
        "Hi",
        1_800_000_000_000,
    )])
    .await?;

    read_inbox(&provider).await?;

    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(requests.len(), 2);

    let (list_path, list_query, list_auth) = &requests[0];
    assert_eq!(list_path, "list");
    assert_eq!(list_query, "includeSpamTrash=true&maxResults=100");
    assert_eq!(list_auth, "Bearer ya29.mail-access");

    let (get_path, get_query, get_auth) = &requests[1];
    assert_eq!(get_path, "get m1");
    // `metadata` returns headers, labels and the snippet: never the body.
    assert_eq!(
        get_query,
        "format=metadata&metadataHeaders=From&metadataHeaders=To&metadataHeaders=Subject"
    );
    assert_eq!(get_auth, "Bearer ya29.mail-access");
    Ok(())
}

#[tokio::test]
async fn an_empty_inbox_is_an_empty_list() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    // Gmail leaves `messages` out entirely when nothing matches.
    set(&fake.list, (200, json!({ "resultSizeEstimate": 0 })))?;

    assert_eq!(read_inbox(&provider).await?, vec![]);
    Ok(())
}

#[tokio::test]
async fn snippets_are_unescaped_and_read_messages_are_not_unread() -> anyhow::Result<()> {
    let mut read_message = message("m1", "ada@example.com", "Lunch", 1_800_000_000_000);
    read_message["labelIds"] = json!(["INBOX"]);
    read_message["snippet"] = json!("It&#39;s on me &amp; Grace &lt;3");
    let (provider, _fake) = gmail_with(vec![read_message]).await?;

    let emails = read_inbox(&provider).await?;

    assert_eq!(emails[0].snippet, "It's on me & Grace <3");
    assert!(!emails[0].unread);
    Ok(())
}

#[tokio::test]
async fn a_message_without_a_subject_has_an_empty_subject() -> anyhow::Result<()> {
    let mut no_subject = message("m1", "ada@example.com", "ignored", 1_800_000_000_000);
    no_subject["payload"] = json!({ "headers": [{ "name": "from", "value": "ada@example.com" }] });
    let (provider, _fake) = gmail_with(vec![no_subject]).await?;

    let emails = read_inbox(&provider).await?;

    assert_eq!(emails[0].subject, "");
    // Header names are matched whatever their case.
    assert_eq!(emails[0].sender.address, "ada@example.com");
    Ok(())
}

#[tokio::test]
async fn one_unusable_message_is_skipped_not_fatal() -> anyhow::Result<()> {
    let mut undated = message("undated", "ada@example.com", "No date", 0);
    undated
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("message is an object"))?
        .remove("internalDate");

    let (provider, fake) = gmail_with(vec![
        message("good", "ada@example.com", "Good", 1_800_000_000_000),
        undated,
        message("deleted", "ada@example.com", "Gone", 1_800_000_000_000),
    ])
    .await?;

    // Deleted between the list and the fetch: Gmail answers 404 for it.
    fake.messages
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .remove("deleted");

    let emails = read_inbox(&provider).await?;

    let ids: Vec<_> = emails
        .iter()
        .map(|email| email.provider_id.as_str())
        .collect();
    assert_eq!(ids, ["good"]);
    Ok(())
}

#[tokio::test]
async fn a_refused_token_is_access_rejected() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.list,
        (
            401,
            json!({ "error": { "message": "Invalid Credentials" } }),
        ),
    )?;

    let result = read_inbox(&provider).await;

    assert!(matches!(result, Err(MailError::AccessRejected)));
    Ok(())
}

#[tokio::test]
async fn other_failures_are_unavailable_and_carry_googles_reason() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.list,
        (
            403,
            json!({ "error": { "message": "Gmail API has not been used in project 1 before or it is disabled." } }),
        ),
    )?;

    let result = read_inbox(&provider).await;

    let Err(MailError::Unavailable(cause)) = result else {
        anyhow::bail!("expected an unavailable error");
    };
    assert!(cause.to_string().contains("Gmail API has not been used"));
    // The reason is for logs; the token must never be part of it.
    assert!(!format!("{cause:?}").contains("ya29"));
    Ok(())
}

#[tokio::test]
async fn a_failure_fetching_a_message_fails_the_import() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message(
        "m1",
        "ada@example.com",
        "Hi",
        1_800_000_000_000,
    )])
    .await?;
    // Malformed where a message should be: not a 404, so not skippable.
    set(
        &fake.messages,
        HashMap::from([("m1".to_owned(), json!({ "unexpected": true }))]),
    )?;

    let result = read_inbox(&provider).await;

    assert!(matches!(result, Err(MailError::Unavailable(_))));
    Ok(())
}

// ---- Opening a message -------------------------------------------------------

fn base64url(text: &[u8]) -> String {
    URL_SAFE.encode(text)
}

/// A message as `format=full` returns it: HTML and plain alternatives inside
/// a multipart/mixed that also carries an attachment.
fn full_message(id: &str, plain: Option<&str>, html: Option<&str>) -> Value {
    let mut alternatives = Vec::new();

    if let Some(plain) = plain {
        alternatives.push(json!({
            "mimeType": "text/plain",
            "filename": "",
            "headers": [{ "name": "Content-Type", "value": "text/plain; charset=\"UTF-8\"" }],
            "body": { "size": plain.len(), "data": base64url(plain.as_bytes()) },
        }));
    }

    if let Some(html) = html {
        alternatives.push(json!({
            "mimeType": "text/html",
            "filename": "",
            "headers": [{ "name": "Content-Type", "value": "text/html; charset=UTF-8" }],
            "body": { "size": html.len(), "data": base64url(html.as_bytes()) },
        }));
    }

    json!({
        "id": id,
        "threadId": format!("thread-{id}"),
        "labelIds": ["INBOX"],
        "snippet": "preview",
        "internalDate": "1800000000000",
        "payload": {
            "mimeType": "multipart/mixed",
            "filename": "",
            "headers": [
                { "name": "From", "value": "Ada Lovelace <ada@example.com>" },
                { "name": "To", "value": "me@example.com, team@example.com" },
                { "name": "Subject", "value": "Report" },
                { "name": "Message-ID", "value": format!("<{id}@mail.example>") },
                { "name": "References", "value": "<start@mail.example>" },
            ],
            "body": { "size": 0 },
            "parts": [
                {
                    "mimeType": "multipart/alternative",
                    "filename": "",
                    "headers": [],
                    "body": { "size": 0 },
                    "parts": alternatives,
                },
                {
                    "mimeType": "text/plain",
                    "filename": "notes.txt",
                    "headers": [],
                    "body": { "size": 12, "attachmentId": "att-1" },
                },
            ],
        },
    })
}

#[tokio::test]
async fn opening_a_message_returns_its_plain_text_and_recipients() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![full_message(
        "m1",
        Some("Hello,\n\nthe numbers are in.\n"),
        Some("<p>Hello,</p><p>the numbers are in.</p>"),
    )])
    .await?;

    let content = provider.message_content(&token(), "m1").await?;

    assert_eq!(
        content,
        MessageContent {
            to: "me@example.com, team@example.com".to_owned(),
            text: "Hello,\n\nthe numbers are in.\n".to_owned(),
            // The HTML version comes along untouched.
            html: Some("<p>Hello,</p><p>the numbers are in.</p>".to_owned()),
            // As written: the service decides what of it is used.
            thread: ThreadHeaders {
                thread_id: "thread-m1".to_owned(),
                message_id: "<m1@mail.example>".to_owned(),
                references: "<start@mail.example>".to_owned(),
            },
        }
    );

    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(
        requests.last(),
        Some(&(
            "get m1".to_owned(),
            "format=full".to_owned(),
            "Bearer ya29.mail-access".to_owned()
        ))
    );
    Ok(())
}

#[tokio::test]
async fn an_html_only_message_gets_a_text_version_with_no_markup() -> anyhow::Result<()> {
    let (provider, _fake) = gmail_with(vec![full_message(
        "m1",
        None,
        Some("<html><body><h1>Sale!</h1><p>Up to <b>50%</b> off.</p><script>alert(1)</script></body></html>"),
    )])
    .await?;

    let content = provider.message_content(&token(), "m1").await?;

    assert!(content.text.contains("Sale!"));
    assert!(content.text.contains("50%"));
    assert!(
        !content.text.contains('<'),
        "markup survived: {:?}",
        content.text
    );
    assert!(
        !content.text.contains("alert(1)"),
        "script survived: {:?}",
        content.text
    );
    Ok(())
}

#[tokio::test]
async fn an_attachment_is_never_mistaken_for_the_message_text() -> anyhow::Result<()> {
    // No inline text at all: only the attached notes.txt is text/plain.
    let (provider, _fake) = gmail_with(vec![full_message("m1", None, None)]).await?;

    let content = provider.message_content(&token(), "m1").await?;

    assert_eq!(content.text, "");
    assert_eq!(content.html, None);
    Ok(())
}

#[tokio::test]
async fn text_in_another_charset_is_decoded() -> anyhow::Result<()> {
    let mut message = full_message("m1", Some("placeholder"), None);
    // "café" in ISO-8859-1: the é is the single byte 0xE9.
    message["payload"]["parts"][0]["parts"][0] = json!({
        "mimeType": "text/plain",
        "filename": "",
        "headers": [{ "name": "content-type", "value": "text/plain; charset=ISO-8859-1" }],
        "body": { "size": 4, "data": base64url(&[b'c', b'a', b'f', 0xE9]) },
    });
    let (provider, _fake) = gmail_with(vec![message]).await?;

    let content = provider.message_content(&token(), "m1").await?;

    assert_eq!(content.text, "café");
    Ok(())
}

#[tokio::test]
async fn opening_a_message_that_is_gone_is_not_found() -> anyhow::Result<()> {
    let (provider, _fake) = gmail_with(vec![]).await?;

    let result = provider.message_content(&token(), "deleted").await;

    assert!(matches!(result, Err(MailError::NotFound)));
    Ok(())
}

// ---- Sending -------------------------------------------------------------------

/// The body of an RFC 5322 message, base64-decoded.
fn decoded_body(message: &str) -> anyhow::Result<String> {
    let (_headers, body) = message
        .split_once("\r\n\r\n")
        .ok_or_else(|| anyhow::anyhow!("no blank line after the headers"))?;

    Ok(String::from_utf8(
        STANDARD.decode(body.replace("\r\n", ""))?,
    )?)
}

fn sent_messages(fake: &FakeGmail) -> anyhow::Result<Vec<String>> {
    Ok(fake
        .sent
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone())
}

#[tokio::test]
async fn sending_posts_the_message_as_rfc_5322_with_the_token() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    let email = OutgoingEmail::new(
        "grace@example.com, alan@example.com",
        "Lunch?",
        "Noon at the usual place.\nBring the notes.",
    )?;

    provider.send(&token(), &email).await?;

    let sent = sent_messages(&fake)?;
    assert_eq!(sent.len(), 1);
    let message = &sent[0];

    assert!(message.starts_with("To: grace@example.com,\r\n alan@example.com\r\n"));
    assert!(message.contains("\r\nSubject: Lunch?\r\n"));
    assert!(message.contains("\r\nMIME-Version: 1.0\r\n"));
    assert!(message.contains("\r\nContent-Type: text/plain; charset=\"UTF-8\"\r\n"));
    assert!(message.contains("\r\nContent-Transfer-Encoding: base64\r\n"));
    // Gmail fills in the sender; the app never claims one.
    assert!(!message.contains("From:"));
    assert_eq!(
        decoded_body(message)?,
        "Noon at the usual place.\nBring the notes."
    );

    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(
        requests.last(),
        Some(&(
            "send".to_owned(),
            String::new(),
            "Bearer ya29.mail-access".to_owned()
        ))
    );
    Ok(())
}

#[tokio::test]
async fn a_non_ascii_subject_and_body_survive_the_trip() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    let subject = "Déjeuner à midi — 日本語のテスト ".repeat(4);
    let email = OutgoingEmail::new("grace@example.com", &subject, "Ça va? 🙂")?;

    provider.send(&token(), &email).await?;

    let message = sent_messages(&fake)?.remove(0);
    let (headers, _) = message
        .split_once("\r\n\r\n")
        .ok_or_else(|| anyhow::anyhow!("no blank line after the headers"))?;

    // Headers are pure ASCII and no line is over the 78-character guideline.
    assert!(headers.is_ascii());
    assert!(headers.lines().all(|line| line.len() <= 78), "{headers}");

    // Decoding the encoded words gives the subject back.
    let subject_header = headers
        .split("\r\n")
        .skip_while(|line| !line.starts_with("Subject: "))
        .take_while(|line| line.starts_with("Subject: ") || line.starts_with(' '))
        .collect::<Vec<_>>()
        .join("");
    let mut decoded = Vec::new();
    for word in subject_header.trim_start_matches("Subject: ").split(' ') {
        let encoded = word
            .strip_prefix("=?UTF-8?B?")
            .and_then(|rest| rest.strip_suffix("?="))
            .ok_or_else(|| anyhow::anyhow!("not an encoded word: {word:?}"))?;
        decoded.extend(STANDARD.decode(encoded)?);
    }
    assert_eq!(String::from_utf8(decoded)?, subject.trim());

    assert_eq!(decoded_body(&message)?, "Ça va? 🙂");
    Ok(())
}

#[tokio::test]
async fn long_text_is_wrapped_into_short_base64_lines() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    let body = "All work and no play makes Jack a dull boy. ".repeat(200);
    let email = OutgoingEmail::new("grace@example.com", "Draft", &body)?;

    provider.send(&token(), &email).await?;

    let message = sent_messages(&fake)?.remove(0);
    assert!(message.split("\r\n").all(|line| line.len() <= 78));
    assert_eq!(decoded_body(&message)?, body);
    Ok(())
}

#[tokio::test]
async fn a_message_gmail_refuses_is_rejected_with_its_reason() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.send_answer,
        Some((400, json!({ "error": { "message": "Invalid To header" } }))),
    )?;
    let email = OutgoingEmail::new("grace@example.com", "Hi", "Hello")?;

    let result = provider.send(&token(), &email).await;

    let Err(MailError::Rejected(reason)) = result else {
        anyhow::bail!("expected a rejection");
    };
    assert_eq!(reason, "Invalid To header");
    Ok(())
}

#[tokio::test]
async fn a_new_message_names_no_thread_and_no_earlier_message() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    let email = OutgoingEmail::new("grace@example.com", "Hi", "Hello")?;

    provider.send(&token(), &email).await?;

    let message = &sent_messages(&fake)?[0];
    assert!(!message.contains("In-Reply-To:"));
    assert!(!message.contains("References:"));
    assert_eq!(
        *fake
            .sent_thread_ids
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        [None]
    );
    Ok(())
}

#[tokio::test]
async fn an_answer_names_its_thread_and_the_message_it_answers() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    let thread = ReplyThread::new(&ThreadHeaders {
        thread_id: "18c2f0a1b2c3d4e5".to_owned(),
        message_id: "<m2@mail.example>".to_owned(),
        references: "<m0@mail.example> <m1@mail.example>".to_owned(),
    })
    .ok_or_else(|| anyhow::anyhow!("a valid thread"))?;
    let email = OutgoingEmail::new("ada@example.com", "Re: Report", "Thanks.")?.in_thread(thread);

    provider.send(&token(), &email).await?;

    let message = &sent_messages(&fake)?[0];
    assert!(message.contains("\r\nSubject: Re: Report\r\nIn-Reply-To: <m2@mail.example>\r\n"));
    assert!(message.contains(
        "\r\nReferences: <m0@mail.example>\r\n <m1@mail.example>\r\n <m2@mail.example>\r\n"
    ));
    assert_eq!(decoded_body(message)?, "Thanks.");
    assert_eq!(
        *fake
            .sent_thread_ids
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        [Some("18c2f0a1b2c3d4e5".to_owned())]
    );
    Ok(())
}

#[tokio::test]
async fn sending_with_a_refused_token_is_access_rejected() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.send_answer,
        Some((
            401,
            json!({ "error": { "message": "Invalid Credentials" } }),
        )),
    )?;
    let email = OutgoingEmail::new("grace@example.com", "Hi", "Hello")?;

    let result = provider.send(&token(), &email).await;

    assert!(matches!(result, Err(MailError::AccessRejected)));
    Ok(())
}

#[tokio::test]
async fn only_the_persons_visible_labels_are_listed_with_their_names() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    set(
        &fake.labels,
        json!({ "labels": [
            { "id": "INBOX", "name": "INBOX", "type": "system" },
            { "id": "CATEGORY_PROMOTIONS", "name": "CATEGORY_PROMOTIONS", "type": "system" },
            { "id": "Label_12", "name": "Receipts", "type": "user", "labelListVisibility": "labelShow" },
            { "id": "Label_3", "name": "travel/2027", "type": "user" },
            { "id": "Label_9", "name": "Hidden", "type": "user", "labelListVisibility": "labelHide" },
            { "id": "Odd_1", "name": "Not Gmail's form", "type": "user" },
        ]}),
    )?;

    let labels = provider.labels(&token()).await?;

    assert_eq!(
        labels,
        [
            UserLabel {
                id: "Label_12".to_owned(),
                name: "Receipts".to_owned(),
            },
            UserLabel {
                id: "Label_3".to_owned(),
                name: "travel/2027".to_owned(),
            },
        ]
    );
    let paths: Vec<String> = requests(&fake)?
        .into_iter()
        .map(|(path, ..)| path)
        .collect();
    assert_eq!(paths, ["labels"]);
    Ok(())
}

// ---- Forwarding ------------------------------------------------------------------

/// A message with an HTML version that shows an inline picture, and an
/// attachment Gmail serves separately.
fn message_with_pictures(id: &str) -> Value {
    json!({
        "id": id,
        "threadId": "18c2f0a1b2c3d4e5",
        "labelIds": ["INBOX"],
        "snippet": "preview",
        "internalDate": "1800000000000",
        "payload": {
            "mimeType": "multipart/mixed",
            "filename": "",
            "headers": [{ "name": "Subject", "value": "Pictures" }],
            "body": { "size": 0 },
            "parts": [
                {
                    "mimeType": "multipart/related",
                    "filename": "",
                    "headers": [],
                    "body": { "size": 0 },
                    "parts": [
                        {
                            "mimeType": "multipart/alternative",
                            "filename": "",
                            "headers": [],
                            "body": { "size": 0 },
                            "parts": [
                                {
                                    "mimeType": "text/plain",
                                    "filename": "",
                                    "headers": [],
                                    "body": { "size": 5, "data": base64url(b"Hello") },
                                },
                                {
                                    "mimeType": "text/html",
                                    "filename": "",
                                    "headers": [],
                                    "body": { "size": 30, "data": base64url(b"<p>Hello <img src=\"cid:logo@x\"></p>") },
                                },
                            ],
                        },
                        {
                            "mimeType": "image/png",
                            "filename": "logo.png",
                            "headers": [
                                { "name": "Content-ID", "value": "<logo@x>" },
                                { "name": "Content-Disposition", "value": "inline; filename=\"logo.png\"" },
                            ],
                            "body": { "size": 4, "data": base64url(b"\x89PNG") },
                        },
                    ],
                },
                {
                    "mimeType": "application/pdf",
                    "filename": "résumé.pdf",
                    "headers": [{ "name": "Content-Disposition", "value": "attachment; filename=\"résumé.pdf\"" }],
                    "body": { "size": 4, "attachmentId": "ANGjdJ_pdf-1" },
                },
            ],
        },
    })
}

#[tokio::test]
async fn a_messages_pictures_and_attachments_are_fetched_without_its_text() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message_with_pictures("m1")]).await?;
    fake.attachments
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .insert(
            "ANGjdJ_pdf-1".to_owned(),
            json!({ "size": 4, "data": base64url(b"%PDF") }),
        );

    let parts = provider.message_parts(&token(), "m1", 1_000, false).await?;

    assert_eq!(
        parts,
        [
            MessagePart {
                mime_type: "image/png".to_owned(),
                filename: "logo.png".to_owned(),
                content_id: "<logo@x>".to_owned(),
                inline: true,
                data: b"\x89PNG".to_vec(),
            },
            MessagePart {
                mime_type: "application/pdf".to_owned(),
                filename: "résumé.pdf".to_owned(),
                content_id: String::new(),
                inline: false,
                data: b"%PDF".to_vec(),
            },
        ]
    );

    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert!(requests.iter().any(|(path, _, authorization)| {
        path == "attachment m1/ANGjdJ_pdf-1" && authorization == "Bearer ya29.mail-access"
    }));
    Ok(())
}

#[tokio::test]
async fn parts_too_large_to_forward_are_refused_before_they_are_downloaded() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message_with_pictures("m1")]).await?;

    let result = provider.message_parts(&token(), "m1", 7, false).await;

    assert!(matches!(result, Err(MailError::TooLarge)));
    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert!(
        !requests
            .iter()
            .any(|(path, _, _)| path.starts_with("attachment"))
    );
    Ok(())
}

/// The parts of a MIME body between `--boundary` lines, each split into
/// its headers and its content.
fn mime_parts<'a>(mime: &'a str, boundary: &str) -> Vec<(&'a str, &'a str)> {
    mime.split(&format!("--{boundary}"))
        .skip(1)
        .filter(|part| !part.starts_with("--"))
        .filter_map(|part| part.trim_start_matches("\r\n").split_once("\r\n\r\n"))
        .collect()
}

fn base64_text(content: &str) -> anyhow::Result<String> {
    Ok(String::from_utf8(
        STANDARD.decode(content.trim_end().replace("\r\n", ""))?,
    )?)
}

#[tokio::test]
async fn a_forward_is_uploaded_whole_with_its_pictures_attachments_and_thread() -> anyhow::Result<()>
{
    let (provider, fake) = gmail_with(vec![]).await?;
    let original = emails_core::models::Email {
        id: emails_core::models::EmailId(uuid::Uuid::nil()),
        sender: Sender {
            name: "Ada <Lovelace>".to_owned(),
            address: "ada@example.com".to_owned(),
        },
        subject: "Pictures & <more>".to_owned(),
        snippet: String::new(),
        received_at: Utc
            .timestamp_opt(1_800_000_000, 0)
            .single()
            .unwrap_or_default(),
        unread: false,
        recipients: String::new(),
    };
    let content = MessageContent {
        to: "me@example.com".to_owned(),
        text: "Hello".to_owned(),
        html: Some(
            "<html><head><style>p{}</style></head><BODY class=\"x\"><p>Hello <img src=\"cid:logo@x\"></p></body></html>"
                .to_owned(),
        ),
        thread: ThreadHeaders::default(),
    };
    let parts = vec![
        MessagePart {
            mime_type: "image/png".to_owned(),
            filename: "logo.png".to_owned(),
            content_id: "<logo@x>".to_owned(),
            inline: true,
            data: b"\x89PNG".to_vec(),
        },
        MessagePart {
            mime_type: "application/pdf".to_owned(),
            filename: "résumé \"final\".pdf".to_owned(),
            content_id: String::new(),
            inline: false,
            data: b"%PDF".to_vec(),
        },
    ];
    let thread = ReplyThread::new(&ThreadHeaders {
        thread_id: "18c2f0a1b2c3d4e5".to_owned(),
        message_id: "<m1@mail.example>".to_owned(),
        references: String::new(),
    })
    .ok_or_else(|| anyhow::anyhow!("a valid thread"))?;
    let email = OutgoingEmail::new("grace@example.com", "Fwd: Pictures", "Have a look.")?
        .carrying(CarriedOriginal::new(
            &original,
            &content,
            parts,
            OriginalStyle::Forward,
        )?)
        .in_thread(thread);

    provider.send(&token(), &email).await?;

    // Through the upload endpoint, not the JSON one.
    assert!(sent_messages(&fake)?.is_empty());
    let uploads = fake
        .uploads
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    assert_eq!(uploads.len(), 1);
    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    assert!(requests.contains(&(
        "upload".to_owned(),
        "uploadType=multipart".to_owned(),
        "Bearer ya29.mail-access".to_owned()
    )));

    let upload = mime_parts(&uploads[0], UPLOAD_BOUNDARY);
    assert_eq!(upload.len(), 2);
    assert_eq!(upload[0].1.trim(), r#"{"threadId":"18c2f0a1b2c3d4e5"}"#);
    let message = upload[1].1;
    assert!(message.starts_with("To: grace@example.com\r\nSubject: Fwd: Pictures\r\n"));
    assert!(message.contains("\r\nIn-Reply-To: <m1@mail.example>\r\n"));
    assert!(message.contains(&format!(
        "Content-Type: multipart/mixed; boundary=\"{MIXED_BOUNDARY}\""
    )));

    // Mixed: the message itself, then the attachment.
    let mixed = mime_parts(message, MIXED_BOUNDARY);
    assert_eq!(mixed.len(), 2);
    assert!(mixed[1].0.contains("Content-Type: application/pdf\r\n"));
    assert!(mixed[1].0.contains(
        "Content-Disposition: attachment;\r\n filename*=UTF-8''r%C3%A9sum%C3%A9%20_final_.pdf"
    ));
    assert_eq!(base64_text(mixed[1].1)?, "%PDF");

    // Related: the text and HTML versions, then the picture they show.
    let related = mime_parts(mixed[0].1, RELATED_BOUNDARY);
    assert_eq!(related.len(), 2);
    assert!(related[1].0.contains("Content-Type: image/png\r\n"));
    assert!(related[1].0.contains("Content-ID: <logo@x>\r\n"));
    assert!(related[1].0.contains("Content-Disposition: inline;"));

    let alternative = mime_parts(related[0].1, ALTERNATIVE_BOUNDARY);
    assert_eq!(alternative.len(), 2);
    let text = base64_text(alternative[0].1)?;
    assert!(text.starts_with("Have a look.\n\n---------- Forwarded message ---------\n"));
    assert!(text.contains("From: Ada <Lovelace> <ada@example.com>\n"));
    assert!(text.ends_with("\n\nHello"));

    let html = base64_text(alternative[1].1)?;
    assert!(alternative[1].0.contains("Content-Type: text/html"));
    // The original's body, as the sender wrote it, without its page around it.
    assert!(html.contains("<p>Hello <img src=\"cid:logo@x\"></p>"));
    assert!(!html.contains("<html>"));
    assert!(!html.contains("<style>"));
    // Everything else is the app's own, escaped.
    assert!(html.contains("From: Ada &lt;Lovelace&gt; &lt;ada@example.com&gt;"));
    assert!(html.contains("Subject: Pictures &amp; &lt;more&gt;"));
    assert!(html.starts_with("<div dir=\"ltr\">Have a look.</div>"));
    Ok(())
}

#[test]
fn a_long_file_name_is_split_over_lines_and_never_ends_the_header() {
    let parameter = filename_parameter(&"é\r\nBcc: x;".repeat(20));

    assert!(parameter.starts_with("filename*0*=UTF-8''%C3%A9%0D%0ABcc%3A%20x%3B"));
    for line in parameter.split("\r\n") {
        assert!(line.len() < 100);
        assert!(!line.contains('\r') && !line.contains('\n'));
    }
    assert!(parameter.contains(";\r\n filename*1*="));
}

#[test]
fn a_page_without_a_body_element_is_forwarded_whole() {
    assert_eq!(html_body("<p>Hi</p>"), "<p>Hi</p>");
    assert_eq!(html_body("<body><p>Hi</p></body>"), "<p>Hi</p>");
}

#[tokio::test]
async fn a_reply_fetches_only_the_pictures_its_message_shows() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![message_with_pictures("m1")]).await?;

    let parts = provider.message_parts(&token(), "m1", 1_000, true).await?;

    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].mime_type, "image/png");
    let requests = fake
        .requests
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert!(
        !requests
            .iter()
            .any(|(path, _, _)| path.starts_with("attachment"))
    );
    Ok(())
}

#[tokio::test]
async fn a_reply_quotes_the_original_formatted_below_the_text() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;
    let original = emails_core::models::Email {
        id: emails_core::models::EmailId(uuid::Uuid::nil()),
        sender: Sender {
            name: "Sarah".to_owned(),
            address: "sarah@example.com".to_owned(),
        },
        subject: "Your interest".to_owned(),
        snippet: String::new(),
        received_at: Utc
            .timestamp_opt(1_800_000_000, 0)
            .single()
            .unwrap_or_default(),
        unread: false,
        recipients: String::new(),
    };
    let content = MessageContent {
        to: "me@example.com".to_owned(),
        text: "Let me know.\n\nBest,\nSarah".to_owned(),
        html: Some("<body><p>Let me know.</p><img src=\"cid:logo@x\"></body>".to_owned()),
        thread: ThreadHeaders::default(),
    };
    let parts = vec![
        MessagePart {
            mime_type: "image/png".to_owned(),
            filename: "logo.png".to_owned(),
            content_id: "<logo@x>".to_owned(),
            inline: true,
            data: b"\x89PNG".to_vec(),
        },
        MessagePart {
            mime_type: "application/pdf".to_owned(),
            filename: "deck.pdf".to_owned(),
            content_id: String::new(),
            inline: false,
            data: b"%PDF".to_vec(),
        },
    ];
    let email = OutgoingEmail::new("sarah@example.com", "Re: Your interest", "Thanks!")?.carrying(
        CarriedOriginal::new(&original, &content, parts, OriginalStyle::Quote)?,
    );

    provider.send(&token(), &email).await?;

    let uploads = fake
        .uploads
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    let message = mime_parts(&uploads[0], UPLOAD_BOUNDARY)[1].1;
    let mixed = mime_parts(message, MIXED_BOUNDARY);
    // No attachment is sent again: only the message and its picture.
    assert_eq!(mixed.len(), 1);
    let related = mime_parts(mixed[0].1, RELATED_BOUNDARY);
    assert_eq!(related.len(), 2);
    assert!(related[1].0.contains("Content-ID: <logo@x>\r\n"));

    let alternative = mime_parts(related[0].1, ALTERNATIVE_BOUNDARY);
    let text = base64_text(alternative[0].1)?;
    assert!(text.starts_with("Thanks!\n\nOn "));
    assert!(
        text.contains(" Sarah <sarah@example.com> wrote:\n> Let me know.\n>\n> Best,\n> Sarah")
    );
    assert!(!text.contains("Forwarded message"));

    let html = base64_text(alternative[1].1)?;
    assert!(html.starts_with("<div dir=\"ltr\">Thanks!</div>"));
    assert!(html.contains("Sarah &lt;sarah@example.com&gt; wrote:"));
    assert!(html.contains("<blockquote class=\"gmail_quote\""));
    assert!(html.contains("<p>Let me know.</p><img src=\"cid:logo@x\">"));
    Ok(())
}

#[tokio::test]
async fn revoking_sends_the_token_to_google_in_a_form_body() -> anyhow::Result<()> {
    let (gmail, fake) = gmail_with(vec![]).await?;

    gmail
        .revoke(&MailAccessToken::new("ya29.token-to/withdraw"))
        .await?;

    let revocations = fake
        .revocations
        .lock()
        .map_err(|_| anyhow::anyhow!("poisoned"))?
        .clone();
    assert_eq!(
        revocations,
        [(
            "application/x-www-form-urlencoded".to_owned(),
            "token=ya29.token-to%2Fwithdraw".to_owned()
        )]
    );
    Ok(())
}

#[tokio::test]
async fn a_refused_revocation_is_an_error_without_the_token() -> anyhow::Result<()> {
    let (gmail, fake) = gmail_with(vec![]).await?;
    *fake
        .refuse_revocations
        .lock()
        .map_err(|_| anyhow::anyhow!("poisoned"))? = true;

    let error = gmail
        .revoke(&MailAccessToken::new("ya29.expired"))
        .await
        .err()
        .ok_or_else(|| anyhow::anyhow!("a refused revocation succeeded"))?;

    assert!(!format!("{error:?}").contains("ya29"));
    Ok(())
}

// ---- Marking as read ---------------------------------------------------------

#[tokio::test]
async fn marking_changes_only_that_label_in_one_call() -> anyhow::Result<()> {
    let (provider, fake) = gmail_with(vec![]).await?;

    let ids = ["m-1".to_owned(), "m-2".to_owned()];
    provider
        .set_mark(&token(), &ids, Mark::Unread, false)
        .await?;
    provider
        .set_mark(&token(), &ids, Mark::Starred, true)
        .await?;
    provider
        .set_mark(&token(), &ids, Mark::Trashed, true)
        .await?;

    let modified = fake
        .modified
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    assert_eq!(
        modified,
        [
            json!({ "ids": ["m-1", "m-2"], "removeLabelIds": ["UNREAD"] }),
            json!({
                "ids": ["m-1", "m-2"],
                "addLabelIds": ["STARRED"],
                "removeLabelIds": [],
            }),
            json!({
                "ids": ["m-1", "m-2"],
                "addLabelIds": ["TRASH"],
                "removeLabelIds": ["INBOX", "SPAM"],
            }),
        ]
    );
    assert_eq!(
        requests(&fake)?,
        vec![
            (
                "batchModify".to_owned(),
                String::new(),
                "Bearer ya29.mail-access".to_owned()
            );
            3
        ]
    );
    Ok(())
}
