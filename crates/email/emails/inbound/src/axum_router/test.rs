use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicU32, Ordering},
};

use axum::http::header::CONTENT_SECURITY_POLICY;
use axum::{
    body::Body,
    http::{Request, header::CONTENT_TYPE},
};
use emails_core::{
    html::SafeHtml,
    images::{Image, ImageLinks, ImageType, ImageUrl},
    models::{
        Backfill, Folder, FolderSummary, LabelSummary, MAX_MARKED, MailAccess, MailboxAccess,
        NewMail, Sender, UserLabel,
    },
};
use gyre_crypto::mac::MacKey;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;

const EMAIL_ID: &str = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
const OWNER_ID: &str = "0193a1b2-0000-7000-8000-00000000000a";
const IMPORTING_USER_ID: &str = "0193a1b2-0000-7000-8000-00000000000b";
const BROKEN_USER_ID: &str = "0193a1b2-0000-7000-8000-00000000000c";
const DISCONNECTED_USER_ID: &str = "0193a1b2-0000-7000-8000-00000000000d";
const BUSY_USER_ID: &str = "0193a1b2-0000-7000-8000-00000000000e";
const STRANGER_ID: &str = "0193a1b2-0000-7000-8000-0000000000ff";

fn user(id: &str) -> anyhow::Result<UserId> {
    Ok(UserId(id.parse()?))
}

fn the_email() -> anyhow::Result<Email> {
    Ok(Email {
        id: EmailId(EMAIL_ID.parse()?),
        sender: Sender {
            name: "Ada Lovelace".to_owned(),
            address: "ada@example.com".to_owned(),
        },
        subject: "Notes on the engine".to_owned(),
        snippet: "I have finished the table".to_owned(),
        received_at: DateTime::<Utc>::UNIX_EPOCH,
        unread: true,
        recipients: "me@example.com".to_owned(),
    })
}

/// Signs the image references in the fake service's HTML, as the real
/// service does.
static IMAGE_LINKS: LazyLock<ImageLinks> =
    LazyLock::new(|| ImageLinks::new(MacKey::random().expect("a random key")));

/// What the fake service serves for every image.
const A_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

/// A service with fixed answers.
///
/// [`OWNER_ID`] has one imported email and a connected mailbox;
/// [`IMPORTING_USER_ID`] is mid-import; [`DISCONNECTED_USER_ID`]'s mailbox is
/// not connected; [`BROKEN_USER_ID`] hits a storage failure; everyone else
/// has never imported. Sent messages are remembered.
#[derive(Default)]
struct FakeService {
    sent: Mutex<Vec<(UserId, OutgoingEmail)>>,
    /// Answers sent, with the email each answers. Only [`OWNER_ID`]'s
    /// email can be answered; any other is not found.
    answers: Mutex<Vec<(UserId, EmailId, OutgoingEmail)>>,
    /// Forwards sent, with the email each forwards; as for answers.
    forwards: Mutex<Vec<(UserId, EmailId, OutgoingEmail)>>,
    /// Quoting replies sent, with the email each quotes; as for answers.
    replies: Mutex<Vec<(UserId, EmailId, OutgoingEmail)>>,
    /// Every request to mark emails as read or unread that was accepted,
    /// with the service method it reached.
    marked: Mutex<Vec<(&'static str, UserId, Vec<EmailId>)>>,
    /// Every `limit` the inbox was asked with.
    limits: Mutex<Vec<u32>>,
    /// How many times the sync checked for new mail.
    new_mail_checks: AtomicU32,
    /// Every image address that was fetched.
    fetched_images: Mutex<Vec<String>>,
    /// Every folder the inbox was asked for.
    folders_asked: Mutex<Vec<Folder>>,
    /// Every label whose mail was asked for.
    labels_asked: Mutex<Vec<String>>,
}

impl FakeService {
    fn mark(&self, how: &'static str, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        if owner == user(DISCONNECTED_USER_ID)? {
            return Err(EmailError::MailboxNotConnected);
        }

        if ids.len() > MAX_MARKED {
            return Err(EmailError::TooManyMarked);
        }

        self.marked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push((how, owner, ids.to_vec()));
        Ok(())
    }
}

impl EmailService for FakeService {
    async fn inbox(&self, owner: UserId, folder: Folder, limit: u32) -> Result<Inbox, EmailError> {
        self.limits
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push(limit);
        self.folders_asked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push(folder);

        if owner == user(BROKEN_USER_ID)? {
            return Err(EmailError::Internal(anyhow::anyhow!(
                "connection refused: db.internal:5432"
            )));
        }

        if owner == user(IMPORTING_USER_ID)? {
            return Ok(Inbox {
                mailbox_connected: true,
                import: ImportStatus::Running {
                    stored: 0,
                    inbox_total: Some(250),
                },
                conversations: vec![],
                has_more: false,
            });
        }

        if owner != user(OWNER_ID)? {
            return Ok(Inbox {
                mailbox_connected: false,
                import: ImportStatus::NeverRun,
                conversations: vec![],
                has_more: false,
            });
        }

        Ok(Inbox {
            mailbox_connected: true,
            import: ImportStatus::Completed {
                stored: 1,
                finished_at: DateTime::<Utc>::UNIX_EPOCH,
            },
            conversations: vec![Conversation {
                latest: the_email()?,
                count: 2,
                unread: true,
                starred: true,
                senders: vec!["Ada Lovelace".to_owned(), "Charles Babbage".to_owned()],
            }],
            has_more: false,
        })
    }

    async fn folders(&self, owner: UserId) -> Result<Vec<FolderSummary>, EmailError> {
        if owner != user(OWNER_ID)? {
            return Ok(Folder::ALL
                .into_iter()
                .map(|folder| FolderSummary {
                    folder,
                    total: 0,
                    unread: 0,
                })
                .collect());
        }

        // Ada: 3 unread of 5 in the inbox, 2 drafts, 4 sent.
        Ok(Folder::ALL
            .into_iter()
            .map(|folder| {
                let (total, unread) = match folder {
                    Folder::Inbox => (5, 3),
                    Folder::Drafts => (2, 0),
                    Folder::Sent => (4, 0),
                    _ => (0, 0),
                };
                FolderSummary {
                    folder,
                    total,
                    unread,
                }
            })
            .collect())
    }

    async fn labels(&self, owner: UserId) -> Result<Vec<LabelSummary>, EmailError> {
        if owner != user(OWNER_ID)? {
            return Ok(vec![]);
        }

        Ok(vec![LabelSummary {
            label: UserLabel {
                id: "Label_12".to_owned(),
                name: "Receipts".to_owned(),
            },
            total: 4,
            unread: 1,
        }])
    }

    async fn label_mail(
        &self,
        owner: UserId,
        label_id: &str,
        limit: u32,
    ) -> Result<Inbox, EmailError> {
        if owner != user(OWNER_ID)? || label_id != "Label_12" {
            return Err(EmailError::NotFound);
        }

        self.labels_asked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push(label_id.to_owned());
        self.inbox(owner, Folder::AllMail, limit).await
    }

    async fn connect_mailbox(&self, _owner: UserId, _access: MailAccess) -> Result<(), EmailError> {
        Ok(())
    }

    async fn record_access_not_granted(&self, _owner: UserId) -> Result<(), EmailError> {
        Ok(())
    }

    async fn disconnect_mailbox(&self, _owner: UserId) {}

    async fn mailbox_access(&self, _owner: UserId) -> Result<MailboxAccess, EmailError> {
        Ok(MailboxAccess {
            connected_until: Some(DateTime::<Utc>::UNIX_EPOCH),
            import: ImportStatus::Completed {
                stored: 2,
                finished_at: DateTime::<Utc>::UNIX_EPOCH,
            },
        })
    }

    async fn revoke_mailbox(&self, _owner: UserId) -> bool {
        false
    }

    // The sync these tests start finds no connected mailbox and stops.
    async fn import_new_mail(&self, _owner: UserId) -> Result<NewMail, EmailError> {
        self.new_mail_checks.fetch_add(1, Ordering::SeqCst);
        Ok(NewMail::Disconnected)
    }

    async fn import_older_mail(&self, _owner: UserId) -> Result<Backfill, EmailError> {
        Ok(Backfill::Disconnected)
    }

    async fn record_import_failed(&self, _owner: UserId) -> Result<(), EmailError> {
        Ok(())
    }

    async fn thread(&self, owner: UserId, id: EmailId) -> Result<Vec<Email>, EmailError> {
        let email = the_email()?;

        if owner != user(OWNER_ID)? || id != email.id {
            return Err(EmailError::NotFound);
        }

        let earlier = Email {
            id: EmailId(Uuid::now_v7()),
            sender: Sender {
                name: "Charles Babbage".to_owned(),
                address: "charles@example.com".to_owned(),
            },
            snippet: "Have you finished the table?".to_owned(),
            ..email.clone()
        };
        Ok(vec![earlier, email])
    }

    async fn mark_read(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        self.mark("read", owner, ids)
    }

    async fn mark_conversations_read(
        &self,
        owner: UserId,
        ids: &[EmailId],
    ) -> Result<(), EmailError> {
        self.mark("conversations read", owner, ids)
    }

    async fn trash_conversations(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        self.mark("conversations trashed", owner, ids)
    }

    async fn star(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        self.mark("starred", owner, ids)
    }

    async fn unstar_conversations(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        self.mark("conversations unstarred", owner, ids)
    }

    async fn mark_unread(&self, owner: UserId, ids: &[EmailId]) -> Result<(), EmailError> {
        self.mark("unread", owner, ids)
    }

    async fn open_email(&self, owner: UserId, id: EmailId) -> Result<OpenedEmail, EmailError> {
        if owner == user(DISCONNECTED_USER_ID)? {
            return Err(EmailError::MailboxNotConnected);
        }

        if owner == user(BROKEN_USER_ID)? {
            return Err(EmailError::MailUnavailable);
        }

        if owner == user(BUSY_USER_ID)? {
            return Err(EmailError::RateLimited);
        }

        let email = the_email()?;

        if owner != user(OWNER_ID)? || id != email.id {
            return Err(EmailError::NotFound);
        }

        Ok(OpenedEmail {
            email,
            to: "me@example.com".to_owned(),
            body: "Dear Charles,\n\nthe table is done.".to_owned(),
            has_html: true,
        })
    }

    async fn email_html(&self, owner: UserId, id: EmailId) -> Result<SafeHtml, EmailError> {
        // The same guards as opening.
        self.open_email(owner, id).await?;

        Ok(SafeHtml::sanitize(
            r#"<p>Dear <b>Charles</b></p><img src="https://tracker.example/open.gif" alt="">"#,
            move |url| Some(IMAGE_LINKS.reference(owner, id, url)),
        ))
    }

    async fn email_image(
        &self,
        owner: UserId,
        id: EmailId,
        encoded_url: &str,
        signature: &str,
    ) -> Result<Image, EmailError> {
        let url = IMAGE_LINKS
            .resolve(owner, id, encoded_url, signature)
            .ok_or(EmailError::NotFound)?;

        self.fetched_images
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push(url.as_str().to_owned());

        // For this person the sender's server does not answer.
        if owner == user(BROKEN_USER_ID)? {
            return Err(EmailError::ImageUnavailable);
        }

        Ok(Image {
            kind: ImageType::Png,
            bytes: A_PNG.to_vec(),
        })
    }

    async fn send_email(&self, owner: UserId, email: OutgoingEmail) -> Result<(), EmailError> {
        if owner == user(DISCONNECTED_USER_ID)? {
            return Err(EmailError::MailboxNotConnected);
        }

        if owner == user(BROKEN_USER_ID)? {
            return Err(EmailError::SendRejected("Invalid To header".to_owned()));
        }

        self.sent
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push((owner, email));
        Ok(())
    }

    async fn send_answer(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        if owner != user(OWNER_ID)? || original != the_email()?.id {
            return Err(EmailError::NotFound);
        }

        self.answers
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push((owner, original, email));
        Ok(())
    }

    async fn send_forward(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        if owner != user(OWNER_ID)? || original != the_email()?.id {
            return Err(EmailError::NotFound);
        }

        self.forwards
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push((owner, original, email));
        Ok(())
    }

    async fn send_reply(
        &self,
        owner: UserId,
        original: EmailId,
        email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        if owner != user(OWNER_ID)? || original != the_email()?.id {
            return Err(EmailError::NotFound);
        }

        self.replies
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .push((owner, original, email));
        Ok(())
    }
}

async fn send_to(router: Router, request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    let response = router.oneshot(request).await?;

    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    Ok((status, body))
}

/// Router state over `service`, with a sync driver of its own.
fn state(service: Arc<FakeService>) -> EmailsRouterState<FakeService> {
    EmailsRouterState::new(Arc::clone(&service), MailSync::new(service))
}

/// Send `request` as `caller`, the way the auth middleware would deliver it,
/// to a router over `service`.
async fn send_as_with(
    service: Arc<FakeService>,
    caller: &str,
    request: Request<Body>,
) -> anyhow::Result<(StatusCode, Value)> {
    let router: Router = emails_router(state(service)).layer(Extension(user(caller)?));

    send_to(router, request).await
}

async fn send_as(caller: &str, request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    send_as_with(Arc::new(FakeService::default()), caller, request).await
}

fn get_request(uri: &str) -> anyhow::Result<Request<Body>> {
    Ok(Request::get(uri).body(Body::empty())?)
}

fn send_request(body: &str) -> anyhow::Result<Request<Body>> {
    Ok(Request::post("/send")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))?)
}

const A_MESSAGE: &str =
    r#"{"to": "grace@example.com, alan@example.com", "subject": " Lunch? ", "body": "Noon?"}"#;

// ---- The inbox ---------------------------------------------------------------

#[tokio::test]
async fn a_completed_import_lists_the_emails_as_json() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request("/")?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "mailbox_connected": true,
            "import": {
                "status": "completed",
                "stored_count": 1,
                "inbox_total": null,
                "finished_at": "1970-01-01T00:00:00Z",
            },
            "conversations": [{
                "latest": {
                    "id": EMAIL_ID,
                    "sender_name": "Ada Lovelace",
                    "sender_address": "ada@example.com",
                    "subject": "Notes on the engine",
                    "snippet": "I have finished the table",
                    "received_at": "1970-01-01T00:00:00Z",
                    "unread": true,
                    "recipients": "me@example.com",
                },
                "count": 2,
                "unread": true,
                "starred": true,
                "senders": ["Ada Lovelace", "Charles Babbage"],
            }],
            "has_more": false,
        })
    );
    Ok(())
}

#[tokio::test]
async fn the_inbox_lists_the_folder_asked_for_and_the_inbox_by_default() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    for uri in ["/", "/?folder=sent", "/?folder=all_mail&limit=5"] {
        let (status, _) = send_as_with(Arc::clone(&service), OWNER_ID, get_request(uri)?).await?;
        assert_eq!(status, StatusCode::OK, "{uri}");
    }

    let asked = service
        .folders_asked
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    assert_eq!(asked, [Folder::Inbox, Folder::Sent, Folder::AllMail]);
    Ok(())
}

#[tokio::test]
async fn a_label_is_listed_by_its_id() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    let (status, _) = send_as_with(
        Arc::clone(&service),
        OWNER_ID,
        get_request("/?label=Label_12")?,
    )
    .await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        *service
            .labels_asked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        ["Label_12"]
    );
    Ok(())
}

#[tokio::test]
async fn a_label_that_is_not_the_callers_or_a_label_and_a_folder_is_404() -> anyhow::Result<()> {
    for (caller, uri) in [
        (OWNER_ID, "/?label=Label_99"),
        (STRANGER_ID, "/?label=Label_12"),
        (OWNER_ID, "/?label=Label_12&folder=inbox"),
    ] {
        let (status, _) = send_as(caller, get_request(uri)?).await?;
        assert_eq!(status, StatusCode::NOT_FOUND, "{caller} {uri}");
    }
    Ok(())
}

#[tokio::test]
async fn the_labels_are_listed_read_only_with_unread_counts() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request("/labels")?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!([{ "id": "Label_12", "name": "Receipts", "unread": 1 }])
    );

    // Nothing to write to: only reading is routed.
    let response = emails_router(state(Arc::new(FakeService::default())))
        .layer(Extension(user(OWNER_ID)?))
        .oneshot(Request::post("/labels").body(Body::empty())?)
        .await?;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    Ok(())
}

#[tokio::test]
async fn an_unknown_folder_is_404() -> anyhow::Result<()> {
    for folder in ["INBOX", "Label_123", "outbox", ""] {
        let (status, body) = send_as(OWNER_ID, get_request(&format!("/?folder={folder}"))?).await?;

        assert_eq!(status, StatusCode::NOT_FOUND, "{folder:?}");
        assert_eq!(body["message"], "email not found");
    }
    Ok(())
}

#[tokio::test]
async fn the_folders_come_in_menu_order_with_gmails_counts() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request("/folders")?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!([
            { "folder": "inbox", "count": 3 },
            { "folder": "starred", "count": null },
            { "folder": "important", "count": 0 },
            { "folder": "updates", "count": 0 },
            { "folder": "sent", "count": null },
            { "folder": "drafts", "count": 2 },
            { "folder": "all_mail", "count": null },
            { "folder": "spam", "count": 0 },
            { "folder": "trash", "count": null },
            { "folder": "social", "count": 0 },
            { "folder": "promotions", "count": 0 },
            { "folder": "forums", "count": 0 },
        ])
    );
    Ok(())
}

#[tokio::test]
async fn a_running_import_reports_its_progress() -> anyhow::Result<()> {
    let (status, body) = send_as(IMPORTING_USER_ID, get_request("/")?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["import"],
        json!({ "status": "running", "stored_count": 0, "inbox_total": 250, "finished_at": null })
    );
    Ok(())
}

#[tokio::test]
async fn the_inbox_lists_a_hundred_unless_asked_for_another_number() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    send_as_with(Arc::clone(&service), OWNER_ID, get_request("/")?).await?;
    send_as_with(Arc::clone(&service), OWNER_ID, get_request("/?limit=250")?).await?;

    let limits = service
        .limits
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
        .clone();
    assert_eq!(limits, [100, 250]);
    Ok(())
}

#[tokio::test]
async fn a_limit_that_is_not_a_number_is_a_400() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request("/?limit=all")?).await?;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"].is_string());
    Ok(())
}

/// Wait for the background sync to check for new mail.
async fn a_check_for_new_mail(service: &FakeService) -> anyhow::Result<()> {
    for _ in 0..100 {
        if service.new_mail_checks.load(Ordering::SeqCst) > 0 {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    anyhow::bail!("no check for new mail was started")
}

#[tokio::test]
async fn reading_a_conversation_starts_checking_for_new_mail() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    let (status, _) = send_as_with(
        Arc::clone(&service),
        OWNER_ID,
        get_request(&format!("/{EMAIL_ID}/thread"))?,
    )
    .await?;

    assert_eq!(status, StatusCode::OK);
    a_check_for_new_mail(&service).await
}

#[tokio::test]
async fn sending_starts_checking_for_new_mail_so_the_message_shows() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    let (status, _) =
        send_as_with(Arc::clone(&service), OWNER_ID, send_request(A_MESSAGE)?).await?;

    assert_eq!(status, StatusCode::NO_CONTENT);
    a_check_for_new_mail(&service).await
}

#[tokio::test]
async fn asking_for_the_inbox_starts_checking_for_new_mail() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    send_as_with(Arc::clone(&service), OWNER_ID, get_request("/")?).await?;

    // The check runs in the background; give it a moment.
    for _ in 0..100 {
        if service.new_mail_checks.load(Ordering::SeqCst) > 0 {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    anyhow::bail!("no check for new mail was started")
}

#[tokio::test]
async fn another_user_does_not_see_the_owners_mail() -> anyhow::Result<()> {
    let (status, body) = send_as(STRANGER_ID, get_request("/")?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["import"]["status"], "never_run");
    assert_eq!(body["mailbox_connected"], false);
    assert_eq!(body["conversations"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_storage_failure_is_a_500_that_hides_the_cause() -> anyhow::Result<()> {
    let (status, body) = send_as(BROKEN_USER_ID, get_request("/")?).await?;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body, json!({ "message": "internal error" }));
    Ok(())
}

// ---- Opening an email ----------------------------------------------------------

#[tokio::test]
async fn opening_an_email_returns_it_with_its_text() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request(&format!("/{EMAIL_ID}"))?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "id": EMAIL_ID,
            "sender_name": "Ada Lovelace",
            "sender_address": "ada@example.com",
            "to": "me@example.com",
            "subject": "Notes on the engine",
            "received_at": "1970-01-01T00:00:00Z",
            "body": "Dear Charles,\n\nthe table is done.",
            "has_html": true,
        })
    );
    Ok(())
}

#[tokio::test]
async fn a_conversation_comes_back_oldest_first() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request(&format!("/{EMAIL_ID}/thread"))?).await?;

    assert_eq!(status, StatusCode::OK);
    let senders: Vec<&str> = body["messages"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("no messages"))?
        .iter()
        .filter_map(|message| message["sender_name"].as_str())
        .collect();
    assert_eq!(senders, ["Charles Babbage", "Ada Lovelace"]);
    Ok(())
}

#[tokio::test]
async fn someone_elses_conversation_is_404() -> anyhow::Result<()> {
    let (status, _) = send_as(STRANGER_ID, get_request(&format!("/{EMAIL_ID}/thread"))?).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (malformed, _) = send_as(OWNER_ID, get_request("/not-a-uuid/thread")?).await?;
    assert_eq!(malformed, StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn someone_elses_email_is_404() -> anyhow::Result<()> {
    let (status, body) = send_as(STRANGER_ID, get_request(&format!("/{EMAIL_ID}"))?).await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, json!({ "message": "email not found" }));
    Ok(())
}

#[tokio::test]
async fn opening_with_a_disconnected_mailbox_is_409() -> anyhow::Result<()> {
    let (status, body) =
        send_as(DISCONNECTED_USER_ID, get_request(&format!("/{EMAIL_ID}"))?).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body, json!({ "message": "connect Gmail to continue" }));
    Ok(())
}

#[tokio::test]
async fn an_unreachable_gmail_is_502() -> anyhow::Result<()> {
    let (status, body) = send_as(BROKEN_USER_ID, get_request(&format!("/{EMAIL_ID}"))?).await?;

    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        body,
        json!({ "message": "Gmail could not be reached; try again" })
    );
    Ok(())
}

#[tokio::test]
async fn a_malformed_email_id_is_400_with_a_json_message() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request("/not-a-uuid")?).await?;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"].is_string());
    Ok(())
}

// ---- The HTML version ------------------------------------------------------------

/// Ask for an email's HTML page as `caller` and return its status, content
/// security policy and body text.
async fn html_page(caller: &str, uri: &str) -> anyhow::Result<(StatusCode, String, String)> {
    let router: Router =
        emails_router(state(Arc::new(FakeService::default()))).layer(Extension(user(caller)?));
    let response = router.oneshot(get_request(uri)?).await?;

    let status = response.status();
    let policy = response
        .headers()
        .get(CONTENT_SECURITY_POLICY)
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()?
        .unwrap_or_default();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;

    Ok((status, policy, String::from_utf8(bytes.to_vec())?))
}

#[tokio::test]
async fn the_html_page_loads_its_images_from_this_api_and_never_from_the_sender()
-> anyhow::Result<()> {
    // With or without the option older pages sent.
    for query in ["", "?images=show"] {
        let (status, policy, body) =
            html_page(OWNER_ID, &format!("/{EMAIL_ID}/html{query}")).await?;

        assert_eq!(status, StatusCode::OK, "{query}");
        assert!(body.contains("<p>Dear <b>Charles</b></p>"));
        assert!(!body.contains("tracker.example"), "{query}: {body}");
        assert!(body.contains(r#"<img src="image?u="#), "{query}: {body}");
        assert!(
            policy.contains("img-src data: 'self';"),
            "{query}: {policy}"
        );
        assert!(!policy.contains("https:"), "{query}: {policy}");
    }
    Ok(())
}

#[tokio::test]
async fn the_html_page_is_always_sandboxed_with_no_scripts() -> anyhow::Result<()> {
    let ok = html_page(OWNER_ID, &format!("/{EMAIL_ID}/html")).await?;
    let not_found = html_page(STRANGER_ID, &format!("/{EMAIL_ID}/html")).await?;
    let disconnected = html_page(DISCONNECTED_USER_ID, &format!("/{EMAIL_ID}/html")).await?;
    let unavailable = html_page(BROKEN_USER_ID, &format!("/{EMAIL_ID}/html")).await?;
    let bad_id = html_page(OWNER_ID, "/not-a-uuid/html").await?;

    assert_eq!(ok.0, StatusCode::OK);
    assert_eq!(not_found.0, StatusCode::NOT_FOUND);
    assert_eq!(disconnected.0, StatusCode::CONFLICT);
    assert_eq!(unavailable.0, StatusCode::BAD_GATEWAY);
    assert_eq!(bad_id.0, StatusCode::NOT_FOUND);

    for (status, policy, body) in [ok, not_found, disconnected, unavailable, bad_id] {
        assert!(policy.starts_with("sandbox "), "{status}: {policy}");
        assert!(!policy.contains("allow-scripts"), "{status}");
        assert!(policy.contains("default-src 'none'"), "{status}");
        // Failures are pages too, never JSON dumped into the frame.
        assert!(body.starts_with("<!doctype html>"), "{status}: {body}");
    }
    Ok(())
}

#[tokio::test]
async fn someone_elses_email_has_no_html_page_and_leaks_nothing() -> anyhow::Result<()> {
    let (status, _policy, body) = html_page(STRANGER_ID, &format!("/{EMAIL_ID}/html")).await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.contains("Charles"));
    Ok(())
}

// ---- Sending ---------------------------------------------------------------------

#[tokio::test]
async fn sending_hands_the_validated_message_to_the_service_as_the_caller() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    let (status, body) =
        send_as_with(Arc::clone(&service), OWNER_ID, send_request(A_MESSAGE)?).await?;

    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(body, Value::Null);

    let sent = service
        .sent
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(sent.len(), 1);
    let (sender, email) = &sent[0];
    assert_eq!(*sender, user(OWNER_ID)?);
    assert_eq!(email.to(), ["grace@example.com", "alan@example.com"]);
    assert_eq!(email.subject(), "Lunch?");
    assert_eq!(email.body(), "Noon?");
    Ok(())
}

#[tokio::test]
async fn a_message_without_in_reply_to_is_not_an_answer() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());

    send_as_with(Arc::clone(&service), OWNER_ID, send_request(A_MESSAGE)?).await?;

    let answers = service
        .answers
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert!(answers.is_empty());
    Ok(())
}

#[tokio::test]
async fn an_answer_goes_to_the_service_with_the_email_it_answers() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());
    let request = json!({
        "to": "ada@example.com",
        "subject": "Re: Notes on the engine",
        "body": "Thank you.",
        "in_reply_to": EMAIL_ID,
    });

    let (status, _) = send_as_with(
        Arc::clone(&service),
        OWNER_ID,
        send_request(&request.to_string())?,
    )
    .await?;

    assert_eq!(status, StatusCode::NO_CONTENT);

    let answers = service
        .answers
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(answers.len(), 1);
    let (sender, original, email) = &answers[0];
    assert_eq!(*sender, user(OWNER_ID)?);
    assert_eq!(*original, the_email()?.id);
    assert_eq!(email.to(), ["ada@example.com"]);
    assert_eq!(email.subject(), "Re: Notes on the engine");

    let sent = service
        .sent
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert!(sent.is_empty());
    Ok(())
}

#[tokio::test]
async fn answering_someone_elses_email_is_404_and_nothing_is_sent() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());
    let request = json!({
        "to": "ada@example.com",
        "subject": "Re: Notes on the engine",
        "body": "Thank you.",
        "in_reply_to": EMAIL_ID,
    });

    let (status, _) = send_as_with(
        Arc::clone(&service),
        STRANGER_ID,
        send_request(&request.to_string())?,
    )
    .await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        service
            .answers
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    assert!(
        service
            .sent
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn forward_with_in_reply_to_forwards_that_email() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());
    let request = json!({
        "to": "grace@example.com",
        "subject": "Fwd: Notes on the engine",
        "body": "Have a look.",
        "in_reply_to": EMAIL_ID,
        "forward": true,
    });

    let (status, _) = send_as_with(
        Arc::clone(&service),
        OWNER_ID,
        send_request(&request.to_string())?,
    )
    .await?;

    assert_eq!(status, StatusCode::NO_CONTENT);
    let forwards = service
        .forwards
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(forwards.len(), 1);
    assert_eq!(forwards[0].1, the_email()?.id);
    assert!(
        service
            .answers
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn quote_with_in_reply_to_sends_a_quoting_reply() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());
    let request = json!({
        "to": "ada@example.com",
        "subject": "Re: Notes on the engine",
        "body": "Thank you.",
        "in_reply_to": EMAIL_ID,
        "quote": true,
    });

    let (status, _) = send_as_with(
        Arc::clone(&service),
        OWNER_ID,
        send_request(&request.to_string())?,
    )
    .await?;

    assert_eq!(status, StatusCode::NO_CONTENT);
    let replies = service
        .replies
        .lock()
        .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].1, the_email()?.id);
    Ok(())
}

#[tokio::test]
async fn quote_and_forward_together_or_without_an_email_are_422() -> anyhow::Result<()> {
    let cases = [
        (
            json!({ "to": "a@example.com", "subject": "x", "body": "y", "in_reply_to": EMAIL_ID, "quote": true, "forward": true }),
            "a message cannot both forward and quote",
        ),
        (
            json!({ "to": "a@example.com", "subject": "x", "body": "y", "quote": true }),
            "say which email to quote with in_reply_to",
        ),
    ];

    for (request, message) in cases {
        let service = Arc::new(FakeService::default());
        let (status, body) = send_as_with(
            Arc::clone(&service),
            OWNER_ID,
            send_request(&request.to_string())?,
        )
        .await?;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, json!({ "message": message }));
        assert!(
            service
                .replies
                .lock()
                .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
                .is_empty()
        );
    }
    Ok(())
}

#[tokio::test]
async fn forward_without_an_email_to_forward_is_422_and_nothing_is_sent() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());
    let request = json!({
        "to": "grace@example.com",
        "subject": "Fwd: x",
        "body": "Have a look.",
        "forward": true,
    });

    let (status, body) = send_as_with(
        Arc::clone(&service),
        OWNER_ID,
        send_request(&request.to_string())?,
    )
    .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body,
        json!({ "message": "say which email to forward with in_reply_to" })
    );
    assert!(
        service
            .sent
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn forwarding_someone_elses_email_is_404() -> anyhow::Result<()> {
    let request = json!({
        "to": "grace@example.com",
        "subject": "Fwd: x",
        "body": "",
        "in_reply_to": EMAIL_ID,
        "forward": true,
    });

    let (status, _) = send_as(STRANGER_ID, send_request(&request.to_string())?).await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn an_in_reply_to_that_is_not_an_id_is_400() -> anyhow::Result<()> {
    let request = json!({
        "to": "ada@example.com",
        "subject": "Re: Notes",
        "body": "Thank you.",
        "in_reply_to": "not-an-id",
    });

    let (status, _) = send_as(OWNER_ID, send_request(&request.to_string())?).await?;

    assert!(status.is_client_error());
    Ok(())
}

#[tokio::test]
async fn an_invalid_message_is_422_and_nothing_is_sent() -> anyhow::Result<()> {
    let cases = [
        (
            r#"{"to": "", "subject": "Hi", "body": "Hello"}"#,
            "add at least one recipient",
        ),
        (
            r#"{"to": "Grace <grace@example.com>", "subject": "Hi", "body": "Hello"}"#,
            "\"Grace <grace@example.com>\" is not an email address; use the form name@example.com",
        ),
        (
            r#"{"to": "grace@example.com", "subject": "Hi\r\nBcc: eve@example.com", "body": "Hello"}"#,
            "the subject must be a single line",
        ),
        (
            r#"{"to": "grace@example.com", "subject": "", "body": "  "}"#,
            "write a subject or a message before sending",
        ),
    ];

    for (request, message) in cases {
        let service = Arc::new(FakeService::default());

        let (status, body) =
            send_as_with(Arc::clone(&service), OWNER_ID, send_request(request)?).await?;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{request}");
        assert_eq!(body, json!({ "message": message }));
        assert!(
            service
                .sent
                .lock()
                .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
                .is_empty()
        );
    }
    Ok(())
}

#[tokio::test]
async fn sending_with_a_disconnected_mailbox_is_409() -> anyhow::Result<()> {
    let (status, body) = send_as(DISCONNECTED_USER_ID, send_request(A_MESSAGE)?).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body, json!({ "message": "connect Gmail to continue" }));
    Ok(())
}

#[tokio::test]
async fn a_message_gmail_refuses_is_422_with_its_reason() -> anyhow::Result<()> {
    let (status, body) = send_as(BROKEN_USER_ID, send_request(A_MESSAGE)?).await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body,
        json!({ "message": "Gmail did not accept the message: Invalid To header" })
    );
    Ok(())
}

#[tokio::test]
async fn a_malformed_send_body_is_400_with_a_json_message() -> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, send_request("{not json")?).await?;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"].is_string());
    Ok(())
}

// ---- The guard -------------------------------------------------------------------

// ---- Images in the HTML version ---------------------------------------------------

/// The address of the image in the owner's HTML page, relative to the
/// emails router: `/{id}/image?u=...&s=...`.
async fn the_image_address(caller: &str) -> anyhow::Result<String> {
    let (_, _, body) = html_page(caller, &format!("/{EMAIL_ID}/html")).await?;

    let reference = body
        .split_once(r#"<img src=""#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(reference, _)| reference.replace("&amp;", "&"))
        .ok_or_else(|| anyhow::anyhow!("no image in {body}"))?;

    // The reference is relative to the page's own address.
    Ok(format!("/{EMAIL_ID}/{reference}"))
}

#[tokio::test]
async fn an_image_in_the_page_is_served_by_this_api() -> anyhow::Result<()> {
    let service = Arc::new(FakeService::default());
    let router: Router =
        emails_router(state(Arc::clone(&service))).layer(Extension(user(OWNER_ID)?));

    let response = router
        .oneshot(get_request(&the_image_address(OWNER_ID).await?)?)
        .await?;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[CONTENT_TYPE], "image/png");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        response.headers()[CONTENT_SECURITY_POLICY],
        "default-src 'none'; sandbox"
    );

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    assert_eq!(&bytes[..], A_PNG);
    // The service fetched the address the email named.
    assert_eq!(
        *service
            .fetched_images
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?,
        ["https://tracker.example/open.gif"]
    );
    Ok(())
}

#[tokio::test]
async fn an_image_address_this_api_did_not_write_is_404_and_nothing_is_fetched()
-> anyhow::Result<()> {
    let real = the_image_address(OWNER_ID).await?;
    let (address, signature) = real
        .split_once("&s=")
        .ok_or_else(|| anyhow::anyhow!("unexpected address: {real}"))?;
    // "http://169.254.169.254/latest/meta-data/", base64url-encoded.
    let internal = "aHR0cDovLzE2OS4yNTQuMTY5LjI1NC9sYXRlc3QvbWV0YS1kYXRhLw";
    let other_email = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5c";

    let attempts = [
        // Someone else presenting the owner's reference.
        (STRANGER_ID, real.clone()),
        // The owner's reference moved to another email.
        (OWNER_ID, real.replace(EMAIL_ID, other_email)),
        // Another address under the real signature.
        (
            OWNER_ID,
            format!("/{EMAIL_ID}/image?u={internal}&s={signature}"),
        ),
        // A changed, missing or empty signature.
        (OWNER_ID, format!("{address}&s=AAAA")),
        (OWNER_ID, address.to_owned()),
        (OWNER_ID, format!("{address}&s=")),
        // No reference at all, and an id that is not an id.
        (OWNER_ID, format!("/{EMAIL_ID}/image")),
        (OWNER_ID, "/not-a-uuid/image?u=abc&s=def".to_owned()),
    ];

    for (caller, uri) in attempts {
        let service = Arc::new(FakeService::default());
        let (status, body) = send_as_with(Arc::clone(&service), caller, get_request(&uri)?).await?;

        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(body["message"], "email not found", "{uri}");
        assert!(
            service
                .fetched_images
                .lock()
                .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
                .is_empty(),
            "{uri} was fetched"
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_image_that_cannot_be_loaded_is_502() -> anyhow::Result<()> {
    let url = ImageUrl::parse("https://tracker.example/open.gif")
        .ok_or_else(|| anyhow::anyhow!("not an image address"))?;
    let reference = IMAGE_LINKS.reference(user(BROKEN_USER_ID)?, EmailId(EMAIL_ID.parse()?), &url);

    let (status, body) = send_as(
        BROKEN_USER_ID,
        get_request(&format!("/{EMAIL_ID}/{}", reference.as_str()))?,
    )
    .await?;

    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body["message"], "the image could not be loaded");
    Ok(())
}

#[tokio::test]
async fn without_the_auth_middleware_every_route_fails_closed() -> anyhow::Result<()> {
    let unguarded = || -> Router { emails_router(state(Arc::new(FakeService::default()))) };

    let (inbox, _) = send_to(unguarded(), get_request("/")?).await?;
    let (folders, _) = send_to(unguarded(), get_request("/folders")?).await?;
    let (access, _) = send_to(unguarded(), get_request("/access")?).await?;
    let (open, _) = send_to(unguarded(), get_request(&format!("/{EMAIL_ID}"))?).await?;
    let (thread, _) = send_to(unguarded(), get_request(&format!("/{EMAIL_ID}/thread"))?).await?;
    let (html, _) = send_to(unguarded(), get_request(&format!("/{EMAIL_ID}/html"))?).await?;
    let (image, _) = send_to(
        unguarded(),
        get_request(&format!("/{EMAIL_ID}/image?u=abc&s=def"))?,
    )
    .await?;
    let (send, _) = send_to(unguarded(), send_request(A_MESSAGE)?).await?;
    let (read, _) = send_to(unguarded(), mark_request("/read", r#"{"ids": []}"#)?).await?;
    let (unread, _) = send_to(unguarded(), mark_request("/unread", r#"{"ids": []}"#)?).await?;

    assert_eq!(inbox, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(folders, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(access, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(open, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(thread, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(html, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(image, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(send, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(read, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(unread, StatusCode::INTERNAL_SERVER_ERROR);
    for path in ["/star", "/unstar", "/trash"] {
        let (status, _) = send_to(unguarded(), mark_request(path, r#"{"ids": []}"#)?).await?;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Ok(())
}

#[tokio::test]
async fn a_used_up_gmail_quota_is_a_503_that_says_to_wait() -> anyhow::Result<()> {
    let (status, body) = send_as(BUSY_USER_ID, get_request(&format!("/{EMAIL_ID}"))?).await?;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["message"], "Gmail is busy; try again in a minute");
    Ok(())
}

#[tokio::test]
async fn mailbox_access_says_whether_gmail_is_connected_and_never_shows_the_key()
-> anyhow::Result<()> {
    let (status, body) = send_as(OWNER_ID, get_request("/access")?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "connected": true,
            "connected_until": "1970-01-01T00:00:00Z",
            "import": {
                "status": "completed",
                "stored_count": 2,
                "inbox_total": null,
                "finished_at": "1970-01-01T00:00:00Z",
            },
        })
    );
    Ok(())
}

// ---- Marking as read and unread ----------------------------------------------

fn mark_request(path: &str, body: &str) -> anyhow::Result<Request<Body>> {
    Ok(Request::post(path)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))?)
}

#[tokio::test]
async fn marking_names_the_emails_to_the_service_as_the_caller() -> anyhow::Result<()> {
    for (path, body, how) in [
        ("/read", json!({ "ids": [EMAIL_ID] }), "read"),
        (
            "/read",
            json!({ "ids": [EMAIL_ID], "conversations": true }),
            "conversations read",
        ),
        ("/unread", json!({ "ids": [EMAIL_ID] }), "unread"),
        ("/star", json!({ "ids": [EMAIL_ID] }), "starred"),
        (
            "/trash",
            json!({ "ids": [EMAIL_ID] }),
            "conversations trashed",
        ),
        (
            "/unstar",
            json!({ "ids": [EMAIL_ID] }),
            "conversations unstarred",
        ),
    ] {
        let service = Arc::new(FakeService::default());

        let (status, _) = send_as_with(
            Arc::clone(&service),
            OWNER_ID,
            mark_request(path, &body.to_string())?,
        )
        .await?;

        assert_eq!(status, StatusCode::NO_CONTENT);
        let marked = service
            .marked
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?;
        assert_eq!(*marked, [(how, user(OWNER_ID)?, vec![the_email()?.id])]);
    }
    Ok(())
}

#[tokio::test]
async fn marking_refuses_bad_ids_too_many_and_a_disconnected_mailbox() -> anyhow::Result<()> {
    let one = json!({ "ids": [EMAIL_ID] }).to_string();
    let too_many = json!({ "ids": vec![EMAIL_ID; MAX_MARKED + 1] }).to_string();

    for path in ["/read", "/unread", "/star", "/unstar", "/trash"] {
        let bad_id = mark_request(path, r#"{"ids": ["nope"]}"#)?;
        let (bad_id, _) = send_as(OWNER_ID, bad_id).await?;
        let (too_many, _) = send_as(OWNER_ID, mark_request(path, &too_many)?).await?;
        let (disconnected, _) = send_as(DISCONNECTED_USER_ID, mark_request(path, &one)?).await?;

        assert_eq!(bad_id, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(too_many, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(disconnected, StatusCode::CONFLICT);
    }
    Ok(())
}
