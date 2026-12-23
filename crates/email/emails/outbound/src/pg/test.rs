//! Runs against a real Postgres: `#[sqlx::test]` creates a migrated, empty
//! database per test on the server `DATABASE_URL` points at.

use chrono::TimeZone;
use sqlx::PgPool;

use super::*;

/// Emails reference `users`, so each test owner needs a row there.
async fn a_user(pool: &PgPool, subject: &str) -> anyhow::Result<UserId> {
    let id = sqlx::query_scalar!(
        "INSERT INTO users (google_subject, email, name) VALUES ($1, $2, $3) RETURNING id",
        subject,
        format!("{subject}@example.com"),
        subject,
    )
    .fetch_one(pool)
    .await?;

    Ok(UserId(id))
}

/// A fixed instant, `seconds` after the tests' start time. Whole seconds, so
/// values survive Postgres's microsecond precision unchanged.
fn at(seconds: i64) -> anyhow::Result<DateTime<Utc>> {
    Utc.timestamp_opt(1_800_000_000 + seconds, 0)
        .single()
        .ok_or_else(|| anyhow::anyhow!("invalid timestamp"))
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
        recipients: "Grace Hopper <grace@example.com>".to_owned(),
        labels: vec!["INBOX".to_owned(), "UNREAD".to_owned()],
    }
}

/// An email in `labels`' folders.
fn email_in(subject: &str, received_at: DateTime<Utc>, labels: &[&str]) -> FetchedEmail {
    FetchedEmail {
        unread: labels.contains(&"UNREAD"),
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        ..email(subject, received_at)
    }
}

/// `list`, each conversation reduced to its newest email: the tests below
/// give every email a conversation of its own.
async fn listed(
    repository: &PgEmailRepository,
    owner: UserId,
    folder: Folder,
    limit: u32,
) -> anyhow::Result<Vec<Email>> {
    Ok(repository
        .list(owner, folder, limit)
        .await?
        .into_iter()
        .map(|conversation| conversation.latest)
        .collect())
}

/// `list_label`, reduced the same way.
async fn listed_label(
    repository: &PgEmailRepository,
    owner: UserId,
    label_id: &str,
    limit: u32,
) -> anyhow::Result<Vec<Email>> {
    Ok(repository
        .list_label(owner, label_id, limit)
        .await?
        .into_iter()
        .map(|conversation| conversation.latest)
        .collect())
}

/// Two distinct, valid keys (32 bytes each, base64).
const KEY_A: &str = "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=";
const KEY_B: &str = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=";

/// A repository encrypting with [`KEY_A`].
fn repository(pool: PgPool) -> PgEmailRepository {
    repository_with(pool, KEY_A, None)
}

fn repository_with(pool: PgPool, current: &str, previous: Option<&str>) -> PgEmailRepository {
    let cipher = Cipher::from_base64(current, previous).expect("valid test keys");

    PgEmailRepository::new(pool, cipher)
}

async fn subjects(repository: &PgEmailRepository, owner: UserId) -> anyhow::Result<Vec<String>> {
    Ok(listed(repository, owner, Folder::Inbox, 100)
        .await?
        .into_iter()
        .map(|email| email.subject)
        .collect())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn stored_emails_come_back_whole_and_newest_first(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);

    repository
        .insert_new(
            ada,
            &[
                email("older", at(-200)?),
                FetchedEmail {
                    sender: Sender {
                        name: String::new(),
                        address: "grace@example.com".to_owned(),
                    },
                    unread: false,
                    ..email("newest", at(-10)?)
                },
                email("middle", at(-100)?),
            ],
        )
        .await?;

    let emails = listed(&repository, ada, Folder::Inbox, 100).await?;

    assert_eq!(
        emails
            .iter()
            .map(|e| e.subject.as_str())
            .collect::<Vec<_>>(),
        ["newest", "middle", "older"]
    );
    let newest = &emails[0];
    assert_eq!(newest.sender.name, "");
    assert_eq!(newest.sender.address, "grace@example.com");
    assert_eq!(newest.snippet, "About newest");
    assert_eq!(newest.received_at, at(-10)?);
    assert!(!newest.unread);
    assert!(emails[1].unread);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn list_honours_the_limit(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository
        .insert_new(ada, &[email("old", at(-100)?), email("new", at(-1)?)])
        .await?;

    let emails = listed(&repository, ada, Folder::Inbox, 1).await?;

    assert_eq!(emails.len(), 1);
    assert_eq!(emails[0].subject, "new");
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn inserting_keeps_what_is_stored_and_upserting_replaces_it(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository
        .insert_new(ada, &[email("news", at(-1)?)])
        .await?;

    let read = FetchedEmail {
        unread: false,
        ..email("news", at(-1)?)
    };

    // A copy of older mail that read the message earlier changes nothing...
    repository
        .insert_new(ada, &[read.clone(), email("older", at(-5)?)])
        .await?;
    let emails = listed(&repository, ada, Folder::Inbox, 10).await?;
    assert_eq!(emails.len(), 2);
    assert!(emails[0].unread);

    // ...while the check for new mail brings the stored copy up to date,
    // keeping its id.
    let id_before = emails[0].id;
    repository.upsert(ada, &[read]).await?;
    let emails = listed(&repository, ada, Folder::Inbox, 10).await?;
    assert!(!emails[0].unread);
    assert_eq!(emails[0].id, id_before);
    assert_eq!(repository.count(ada).await?, 2);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn emails_are_looked_up_counted_and_deleted_per_owner(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool);
    repository
        .insert_new(ada, &[email("one", at(-2)?), email("two", at(-1)?)])
        .await?;
    repository
        .insert_new(grace, &[email("one", at(-3)?)])
        .await?;

    let asked = ["id-one", "id-two", "id-three"].map(str::to_owned);
    let mut stored = repository.stored_provider_ids(ada, &asked).await?;
    stored.sort();
    assert_eq!(stored, ["id-one", "id-two"]);
    assert_eq!(
        repository.stored_provider_ids(grace, &asked).await?,
        ["id-one"]
    );

    repository
        .delete_by_provider_ids(ada, &["id-one".to_owned()])
        .await?;

    assert_eq!(subjects(&repository, ada).await?, ["two"]);
    assert_eq!(subjects(&repository, grace).await?, ["one"]);
    assert_eq!(repository.count(ada).await?, 1);
    assert_eq!(repository.count(grace).await?, 1);

    // Empty batches are no-ops, not errors.
    repository.insert_new(ada, &[]).await?;
    repository.upsert(ada, &[]).await?;
    repository.delete_by_provider_ids(ada, &[]).await?;
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_failed_insert_keeps_the_stored_emails(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository
        .insert_new(ada, &[email("kept", at(-1)?)])
        .await?;

    // The same provider id twice in one upsert cannot be applied.
    let result = repository
        .upsert(ada, &[email("twin", at(0)?), email("twin", at(0)?)])
        .await;

    assert!(result.is_err());
    assert_eq!(subjects(&repository, ada).await?, ["kept"]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn an_import_record_follows_a_sync_from_connection_to_completion(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    assert_eq!(repository.import_record(ada).await?, None);

    repository.record_connected(ada, at(0)?).await?;
    let fresh = ImportRecord {
        status: StoredImportStatus::Running,
        started_at: at(0)?,
        progressed_at: at(0)?,
        finished_at: None,
        history_id: None,
        page_token: None,
        older_mail_complete: false,
        inbox_total: None,
    };
    assert_eq!(repository.import_record(ada).await?, Some(fresh.clone()));

    let position = MailboxPosition {
        history_id: "1000".to_owned(),
        inbox_total: Some(250),
    };
    repository.start_from(ada, &position, at(1)?).await?;
    repository
        .save_page_token(ada, Some("page-2"), at(2)?)
        .await?;
    repository.save_history_id(ada, "1007", at(3)?).await?;

    assert_eq!(
        repository.import_record(ada).await?,
        Some(ImportRecord {
            progressed_at: at(3)?,
            history_id: Some("1007".to_owned()),
            page_token: Some("page-2".to_owned()),
            inbox_total: Some(250),
            ..fresh.clone()
        })
    );

    // The last page: complete.
    repository.save_page_token(ada, None, at(4)?).await?;

    assert_eq!(
        repository.import_record(ada).await?,
        Some(ImportRecord {
            status: StoredImportStatus::Completed,
            progressed_at: at(4)?,
            finished_at: Some(at(4)?),
            history_id: Some("1007".to_owned()),
            page_token: None,
            older_mail_complete: true,
            inbox_total: Some(250),
            ..fresh
        })
    );
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn reconnecting_keeps_the_cursors_so_the_import_resumes(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository.record_connected(ada, at(0)?).await?;
    let position = MailboxPosition {
        history_id: "1000".to_owned(),
        inbox_total: None,
    };
    repository.start_from(ada, &position, at(1)?).await?;
    repository
        .save_page_token(ada, Some("page-5"), at(2)?)
        .await?;
    repository.record_failed(ada, at(3)?).await?;

    repository.record_connected(ada, at(3600)?).await?;

    let record = repository
        .import_record(ada)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no record"))?;
    assert_eq!(record.status, StoredImportStatus::Running);
    assert_eq!(record.started_at, at(3600)?);
    assert_eq!(record.history_id.as_deref(), Some("1000"));
    assert_eq!(record.page_token.as_deref(), Some("page-5"));

    // A refused page token starts the walk over, keeping the position.
    repository.restart_older_mail(ada, at(3601)?).await?;
    let record = repository
        .import_record(ada)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no record"))?;
    assert_eq!(record.page_token, None);
    assert_eq!(record.history_id.as_deref(), Some("1000"));
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn reconnecting_after_completion_stays_completed_until_a_fresh_start(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository.record_connected(ada, at(0)?).await?;
    let position = MailboxPosition {
        history_id: "1".to_owned(),
        inbox_total: Some(1),
    };
    repository.start_from(ada, &position, at(1)?).await?;
    repository.save_page_token(ada, None, at(2)?).await?;

    repository.record_connected(ada, at(100)?).await?;
    let status = repository.import_record(ada).await?.map(|r| r.status);
    assert_eq!(status, Some(StoredImportStatus::Completed));

    // An expired change log starts everything over.
    repository.start_from(ada, &position, at(101)?).await?;
    let record = repository
        .import_record(ada)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no record"))?;
    assert_eq!(record.status, StoredImportStatus::Running);
    assert!(!record.older_mail_complete);
    assert_eq!(record.finished_at, None);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn steps_without_a_record_fail_instead_of_doing_nothing(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);

    assert!(repository.save_history_id(ada, "1", at(0)?).await.is_err());
    assert!(repository.save_page_token(ada, None, at(0)?).await.is_err());
    assert!(repository.record_failed(ada, at(0)?).await.is_err());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn missing_mail_access_is_recorded_and_keeps_the_cursors(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository.record_connected(ada, at(0)?).await?;
    let position = MailboxPosition {
        history_id: "42".to_owned(),
        inbox_total: None,
    };
    repository.start_from(ada, &position, at(1)?).await?;

    repository.record_access_not_granted(ada, at(10)?).await?;

    let record = repository
        .import_record(ada)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no record"))?;
    assert_eq!(record.status, StoredImportStatus::AccessNotGranted);
    assert_eq!(record.started_at, at(10)?);
    assert_eq!(record.history_id.as_deref(), Some("42"));
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn an_email_is_found_by_its_owner_with_its_provider_id(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool);
    repository
        .insert_new(ada, &[email("report", at(-1)?)])
        .await?;
    let listed = listed(&repository, ada, Folder::Inbox, 1).await?;
    let id = listed[0].id;

    let found = repository.find(ada, id).await?;

    assert_eq!(
        found,
        Some(StoredEmail {
            provider_id: "id-report".to_owned(),
            email: listed[0].clone(),
        })
    );
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn an_email_is_not_found_by_anyone_else(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool);
    repository
        .insert_new(ada, &[email("ada's", at(-1)?)])
        .await?;
    let adas_email = listed(&repository, ada, Folder::Inbox, 1).await?[0].id;

    assert_eq!(repository.find(grace, adas_email).await?, None);
    assert_eq!(repository.find(ada, EmailId(Uuid::now_v7())).await?, None);
    Ok(())
}

// ---- Encryption at rest -------------------------------------------------------

#[test]
fn the_place_a_value_is_bound_to_has_not_changed() -> anyhow::Result<()> {
    // Every stored value was sealed with these exact bytes. A different
    // format here would make all of them fail to open.
    let owner = UserId("0193a1b2-0000-7000-8000-00000000000a".parse()?);

    assert_eq!(
        place(owner, SUBJECT, "18c2f0a9b3d4e5f6"),
        b"gyre.emails.v1|0193a1b2-0000-7000-8000-00000000000a|subject_enc|18c2f0a9b3d4e5f6"
    );
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn the_database_holds_no_readable_email_content(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(
            ada,
            &[FetchedEmail {
                // Ids are stored in the clear, so give this email opaque
                // ones, as Gmail's are, rather than ones made from its subject.
                provider_id: "18c2f0a9b3d4e5f6".to_owned(),
                thread_id: "18c2f0a9b3d4e5f7".to_owned(),
                ..email("Quarterly numbers", at(-1)?)
            }],
        )
        .await?;

    // Everything Postgres has for the row, as one piece of text.
    let stored = sqlx::query_scalar!(r#"SELECT to_jsonb(emails)::text AS "row!" FROM emails"#)
        .fetch_one(&pool)
        .await?;
    // Ciphertext shows up in that text as hex; decode it back to raw bytes
    // so a plaintext hiding inside a bytea column would be found too.
    let raw = sqlx::query_scalar!(
        r#"
        SELECT sender_name_enc || sender_address_enc || subject_enc || snippet_enc
               || recipients_enc AS "bytes!"
        FROM emails
        "#
    )
    .fetch_one(&pool)
    .await?;

    for secret in [
        "Quarterly numbers",
        "About Quarterly numbers",
        "Ada Lovelace",
        "ada@example.com",
        "Grace Hopper",
        "grace@example.com",
    ] {
        assert!(
            !stored.contains(secret),
            "{secret:?} is readable in the row"
        );
        assert!(
            !raw.windows(secret.len()).any(|w| w == secret.as_bytes()),
            "{secret:?} is readable in the encrypted columns"
        );
    }

    // And it still reads back through the repository.
    assert_eq!(subjects(&repository, ada).await?, ["Quarterly numbers"]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn ciphertext_copied_to_another_person_does_not_show_up_as_their_mail(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(ada, &[email("ada's secret", at(-1)?)])
        .await?;

    // Someone with database access copies Ada's row into Grace's inbox.
    sqlx::query!(
        r#"
        INSERT INTO emails (
            owner_id, provider_id, thread_id, sender_name_enc, sender_address_enc,
            subject_enc, snippet_enc, received_at, unread
        )
        SELECT $2, provider_id, thread_id, sender_name_enc, sender_address_enc,
               subject_enc, snippet_enc, received_at, unread
        FROM emails
        WHERE owner_id = $1
        "#,
        ada.0,
        grace.0,
    )
    .execute(&pool)
    .await?;

    assert!(subjects(&repository, grace).await?.is_empty());
    assert_eq!(subjects(&repository, ada).await?, ["ada's secret"]);

    // Opening it directly fails too, instead of handing over the text.
    let copied = sqlx::query_scalar!("SELECT id FROM emails WHERE owner_id = $1", grace.0)
        .fetch_one(&pool)
        .await?;
    assert!(repository.find(grace, EmailId(copied)).await.is_err());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn emails_sealed_with_a_key_that_is_gone_are_left_out_not_fatal(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    repository_with(pool.clone(), KEY_A, None)
        .insert_new(ada, &[email("sealed with the old key", at(-1)?)])
        .await?;

    // The key was replaced without keeping the old one.
    let with_new_key = repository_with(pool, KEY_B, None);

    assert!(subjects(&with_new_key, ada).await?.is_empty());

    // The next import replaces the unreadable rows.
    with_new_key
        .insert_new(ada, &[email("re-imported", at(0)?)])
        .await?;
    assert_eq!(subjects(&with_new_key, ada).await?, ["re-imported"]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn after_a_key_rotation_old_emails_stay_readable(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    repository_with(pool.clone(), KEY_A, None)
        .insert_new(ada, &[email("before the rotation", at(-1)?)])
        .await?;

    let rotated = repository_with(pool, KEY_B, Some(KEY_A));

    assert_eq!(subjects(&rotated, ada).await?, ["before the rotation"]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn the_table_refuses_anything_that_is_not_an_envelope(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;

    // Plaintext written straight into an encrypted column, as a bug might.
    let result = sqlx::query!(
        r#"
        INSERT INTO emails (
            owner_id, provider_id, thread_id, sender_name_enc, sender_address_enc,
            subject_enc, snippet_enc, received_at, unread
        )
        VALUES ($1, 'm1', 't1', 'Ada', 'ada@example.com', 'Hello', 'Hi there', now(), true)
        "#,
        ada.0,
    )
    .execute(&pool)
    .await;

    assert!(result.is_err());
    Ok(())
}

// ---- Folders ---------------------------------------------------------------------

async fn subjects_in(
    repository: &PgEmailRepository,
    owner: UserId,
    folder: Folder,
) -> anyhow::Result<Vec<String>> {
    Ok(listed(repository, owner, folder, 100)
        .await?
        .into_iter()
        .map(|email| email.subject)
        .collect())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn each_folder_lists_the_emails_with_its_label(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(
            ada,
            &[
                email_in("new", at(-1)?, &["INBOX", "UNREAD", "CATEGORY_PERSONAL"]),
                email_in(
                    "a sale",
                    at(-1)? - chrono::Duration::milliseconds(500),
                    &["INBOX", "CATEGORY_PROMOTIONS"],
                ),
                email_in("sent", at(-2)?, &["SENT"]),
                email_in("draft", at(-3)?, &["DRAFT"]),
                email_in("archived", at(-4)?, &["STARRED"]),
                email_in("junk", at(-5)?, &["SPAM", "UNREAD"]),
                email_in("binned", at(-6)?, &["TRASH"]),
            ],
        )
        .await?;

    assert_eq!(subjects_in(&repository, ada, Folder::Inbox).await?, ["new"]);
    assert_eq!(subjects_in(&repository, ada, Folder::Sent).await?, ["sent"]);
    assert_eq!(
        subjects_in(&repository, ada, Folder::Drafts).await?,
        ["draft"]
    );
    assert_eq!(
        subjects_in(&repository, ada, Folder::Starred).await?,
        ["archived"]
    );
    // The sale is under Promotions, not in Inbox.
    assert_eq!(
        subjects_in(&repository, ada, Folder::Promotions).await?,
        ["a sale"]
    );
    assert_eq!(subjects_in(&repository, ada, Folder::Spam).await?, ["junk"]);
    assert_eq!(
        subjects_in(&repository, ada, Folder::Trash).await?,
        ["binned"]
    );
    assert_eq!(
        subjects_in(&repository, ada, Folder::AllMail).await?,
        ["new", "a sale", "sent", "draft", "archived"]
    );

    // Recipients come back decrypted.
    let sent = listed(&repository, ada, Folder::Sent, 1).await?;
    assert_eq!(sent[0].recipients, "Grace Hopper <grace@example.com>");
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn inbox_keeps_updates_and_starred_or_important_mail(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    let ms = |n| chrono::Duration::milliseconds(n);
    repository
        .insert_new(
            ada,
            &[
                email_in("primary", at(-1)?, &["INBOX", "UNREAD"]),
                email_in(
                    "update",
                    at(-1)? - ms(100),
                    &["INBOX", "UNREAD", "CATEGORY_UPDATES"],
                ),
                email_in(
                    "starred sale",
                    at(-1)? - ms(200),
                    &["INBOX", "STARRED", "CATEGORY_PROMOTIONS"],
                ),
                email_in(
                    "important post",
                    at(-1)? - ms(300),
                    &["INBOX", "UNREAD", "IMPORTANT", "CATEGORY_FORUMS"],
                ),
                email_in(
                    "sale",
                    at(-1)? - ms(400),
                    &["INBOX", "UNREAD", "CATEGORY_PROMOTIONS"],
                ),
                email_in(
                    "archived",
                    at(-1)? - ms(500),
                    &["STARRED", "CATEGORY_UPDATES"],
                ),
            ],
        )
        .await?;

    assert_eq!(
        subjects_in(&repository, ada, Folder::Inbox).await?,
        ["primary", "update", "starred sale", "important post"]
    );
    assert_eq!(
        subjects_in(&repository, ada, Folder::Updates).await?,
        ["update", "archived"]
    );
    assert_eq!(
        subjects_in(&repository, ada, Folder::Starred).await?,
        ["starred sale", "archived"]
    );
    assert_eq!(
        subjects_in(&repository, ada, Folder::Important).await?,
        ["important post"]
    );

    // The counts follow the same rule: three of the four are unread.
    let counts = repository.folder_summaries(ada).await?;
    let inbox = counts
        .iter()
        .find(|summary| summary.folder == Folder::Inbox)
        .map(|summary| (summary.total, summary.unread));
    assert_eq!(inbox, Some((4, 3)));
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn folder_counts_match_what_each_folder_lists(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(
            ada,
            &[
                email_in("a", at(-1)?, &["INBOX", "UNREAD"]),
                email_in(
                    "promo",
                    at(-1)?,
                    &["INBOX", "UNREAD", "CATEGORY_PROMOTIONS"],
                ),
                email_in("b", at(-2)?, &["INBOX"]),
                email_in("c", at(-3)?, &["DRAFT"]),
                email_in("d", at(-4)?, &["SPAM", "UNREAD"]),
            ],
        )
        .await?;
    repository
        .insert_new(grace, &[email_in("g", at(-1)?, &["INBOX", "UNREAD"])])
        .await?;

    let counts = repository.folder_summaries(ada).await?;
    let of = |folder| {
        counts
            .iter()
            .find(|summary| summary.folder == folder)
            .map(|summary| (summary.total, summary.unread))
    };

    assert_eq!(
        counts
            .iter()
            .map(|summary| summary.folder)
            .collect::<Vec<_>>(),
        Folder::ALL
    );
    // The promotion is not counted in Inbox.
    assert_eq!(of(Folder::Inbox), Some((2, 1)));
    assert_eq!(of(Folder::Promotions), Some((1, 1)));
    assert_eq!(of(Folder::Drafts), Some((1, 0)));
    assert_eq!(of(Folder::Spam), Some((1, 1)));
    assert_eq!(of(Folder::AllMail), Some((4, 2)));
    assert_eq!(of(Folder::Trash), Some((0, 0)));
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn mail_copied_before_folders_stays_in_the_inbox_until_refreshed(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(ada, &[email_in("old", at(-1)?, &["SENT"])])
        .await?;
    // What the migration leaves for rows copied before folders existed.
    sqlx::query!("UPDATE emails SET labels = NULL, recipients_enc = NULL")
        .execute(&pool)
        .await?;

    assert_eq!(subjects_in(&repository, ada, Folder::Inbox).await?, ["old"]);
    assert!(
        subjects_in(&repository, ada, Folder::Sent)
            .await?
            .is_empty()
    );
    assert!(
        subjects_in(&repository, ada, Folder::AllMail)
            .await?
            .is_empty()
    );
    assert_eq!(
        listed(&repository, ada, Folder::Inbox, 1).await?[0].recipients,
        ""
    );
    // Not counted as stored, so the copy of the mailbox reads it again...
    assert!(
        repository
            .stored_provider_ids(ada, &["id-old".to_owned()])
            .await?
            .is_empty()
    );

    // ...and inserting it fills in its labels, where a stored row with
    // labels would be left alone.
    repository
        .insert_new(ada, &[email_in("old", at(-1)?, &["SENT"])])
        .await?;
    assert_eq!(subjects_in(&repository, ada, Folder::Sent).await?, ["old"]);
    assert!(
        subjects_in(&repository, ada, Folder::Inbox)
            .await?
            .is_empty()
    );

    repository
        .insert_new(ada, &[email_in("old", at(-1)?, &["INBOX"])])
        .await?;
    assert!(
        subjects_in(&repository, ada, Folder::Inbox)
            .await?
            .is_empty()
    );
    Ok(())
}

// ---- Labels the person made ----------------------------------------------------------

fn label(id: &str, name: &str) -> UserLabel {
    UserLabel {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn labels_are_stored_encrypted_and_counted(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(
            ada,
            &[
                email_in("one", at(-1)?, &["INBOX", "UNREAD", "Label_12"]),
                email_in("two", at(-2)?, &["Label_12", "Label_3"]),
                email_in("three", at(-3)?, &["SENT"]),
            ],
        )
        .await?;
    repository
        .replace_labels(
            ada,
            &[
                label("Label_12", "Divorce lawyer"),
                label("Label_3", "Travel"),
            ],
        )
        .await?;
    repository
        .replace_labels(grace, &[label("Label_12", "Grace's own")])
        .await?;

    let mut summaries = repository.label_summaries(ada).await?;
    summaries.sort_by(|a, b| a.label.id.cmp(&b.label.id));
    assert_eq!(
        summaries,
        [
            LabelSummary {
                label: label("Label_12", "Divorce lawyer"),
                total: 2,
                unread: 1,
            },
            LabelSummary {
                label: label("Label_3", "Travel"),
                total: 1,
                unread: 0,
            },
        ]
    );

    // A label's mail, and only the owner's.
    let listed: Vec<String> = listed_label(&repository, ada, "Label_12", 10)
        .await?
        .into_iter()
        .map(|email| email.subject)
        .collect();
    assert_eq!(listed, ["one", "two"]);
    assert!(
        listed_label(&repository, grace, "Label_12", 10)
            .await?
            .is_empty()
    );

    // The names are not readable in the table.
    let raw =
        sqlx::query_scalar!(r#"SELECT string_agg(name_enc, '') AS "bytes!" FROM email_labels"#)
            .fetch_one(&pool)
            .await?;
    assert!(!raw.windows(7).any(|w| w == b"Divorce"));
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn replacing_labels_drops_the_ones_gmail_no_longer_has(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    repository
        .replace_labels(ada, &[label("Label_1", "Old"), label("Label_2", "Kept")])
        .await?;

    repository
        .replace_labels(ada, &[label("Label_2", "Renamed")])
        .await?;

    let names: Vec<String> = repository
        .label_summaries(ada)
        .await?
        .into_iter()
        .map(|summary| summary.label.name)
        .collect();
    assert_eq!(names, ["Renamed"]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn rows_from_before_labels_were_kept_are_read_again_once(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(ada, &[email_in("old", at(-1)?, &["INBOX"])])
        .await?;
    // What the migration leaves for rows stored before.
    sqlx::query!("UPDATE emails SET labels_version = 1")
        .execute(&pool)
        .await?;

    // Not counted as stored, so the copy reads it again...
    assert!(
        repository
            .stored_provider_ids(ada, &["id-old".to_owned()])
            .await?
            .is_empty()
    );
    // ...and its folders work meanwhile.
    assert_eq!(subjects_in(&repository, ada, Folder::Inbox).await?, ["old"]);

    repository
        .insert_new(ada, &[email_in("old", at(-1)?, &["INBOX", "Label_5"])])
        .await?;
    assert_eq!(
        listed_label(&repository, ada, "Label_5", 10).await?.len(),
        1
    );
    assert_eq!(
        repository
            .stored_provider_ids(ada, &["id-old".to_owned()])
            .await?,
        ["id-old"]
    );
    Ok(())
}

// ---- Conversations -----------------------------------------------------------------

/// `email_in` in conversation `thread`, from `sender`.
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

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn conversations_are_listed_once_and_summed_up(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(
            ada,
            &[
                in_thread("Lunch?", at(-50)?, &["INBOX"], "t-lunch", "Ada"),
                in_thread(
                    "Re: Lunch?",
                    at(-40)?,
                    &["SENT", "STARRED"],
                    "t-lunch",
                    "Grace",
                ),
                in_thread(
                    "Re: Re: Lunch?",
                    at(-30)?,
                    &["INBOX", "UNREAD"],
                    "t-lunch",
                    "Ada",
                ),
                in_thread(
                    "Junk reply",
                    at(-20)?,
                    &["SPAM", "UNREAD"],
                    "t-lunch",
                    "Mallory",
                ),
                in_thread("Older", at(-60)?, &["INBOX"], "t-older", "Ada"),
                in_thread("Oldest", at(-70)?, &["INBOX"], "t-oldest", "Ada"),
            ],
        )
        .await?;

    let inbox = repository.list(ada, Folder::Inbox, 2).await?;

    // Newest conversation first, limited to two conversations, not two
    // messages.
    let summary: Vec<(&str, u32, bool, Vec<String>)> = inbox
        .iter()
        .map(|c| {
            (
                c.latest.subject.as_str(),
                c.count,
                c.unread,
                c.senders.clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "Re: Re: Lunch?",
                3,
                true,
                vec!["Ada".to_owned(), "Grace".to_owned()]
            ),
            ("Older", 1, false, vec!["Ada".to_owned()]),
        ]
    );

    // Starred by one of its messages.
    let starred: Vec<bool> = inbox.iter().map(|c| c.starred).collect();
    assert_eq!(starred, [true, false]);

    // Sent holds Grace's reply, so the whole conversation is there; Spam
    // shows the junk alone.
    let sent = repository.list(ada, Folder::Sent, 10).await?;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].count, 3);
    let spam = repository.list(ada, Folder::Spam, 10).await?;
    assert_eq!(spam.len(), 1);
    assert_eq!(spam[0].latest.subject, "Junk reply");

    // Counts are conversations.
    let counts = repository.folder_summaries(ada).await?;
    let inbox_count = counts
        .iter()
        .find(|summary| summary.folder == Folder::Inbox)
        .map(|summary| (summary.total, summary.unread));
    assert_eq!(inbox_count, Some((3, 1)));
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_thread_is_read_oldest_first_and_only_by_its_owner(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    repository
        .insert_new(
            ada,
            &[
                in_thread("Second", at(-10)?, &["INBOX"], "t-1", "Grace"),
                in_thread("First", at(-20)?, &["SENT"], "t-1", "Ada"),
                in_thread("Elsewhere", at(-5)?, &["INBOX"], "t-2", "Ada"),
            ],
        )
        .await?;
    // Grace happens to have a conversation with the same Gmail id.
    repository
        .insert_new(
            grace,
            &[in_thread("Grace's", at(-1)?, &["INBOX"], "t-1", "Grace")],
        )
        .await?;
    let second = listed(&repository, ada, Folder::Inbox, 10)
        .await?
        .into_iter()
        .find(|email| email.subject == "Second")
        .ok_or_else(|| anyhow::anyhow!("no second email"))?;

    let thread = repository
        .thread(ada, second.id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no thread"))?;

    let subjects: Vec<&str> = thread
        .iter()
        .map(|(email, _)| email.subject.as_str())
        .collect();
    assert_eq!(subjects, ["First", "Second"]);
    assert_eq!(thread[0].1.as_deref(), Some(&["SENT".to_owned()][..]));
    assert_eq!(repository.thread(grace, second.id).await?, None);
    Ok(())
}

// ---- Marking as read ---------------------------------------------------------------

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn marking_read_changes_only_the_owners_named_emails(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    let mail = [
        email_in("a", at(-1)?, &["INBOX", "UNREAD"]),
        email_in("b", at(-2)?, &["INBOX", "UNREAD"]),
        email_in("c", at(-3)?, &["INBOX"]),
    ];
    // Both have messages with the same Gmail ids.
    repository.insert_new(ada, &mail).await?;
    repository.insert_new(grace, &mail).await?;
    let adas = listed(&repository, ada, Folder::Inbox, 10).await?;
    let a_and_c: Vec<EmailId> = adas
        .iter()
        .filter(|email| email.subject != "b")
        .map(|email| email.id)
        .collect();

    // Only the unread one of the two, and nothing of Ada's for Grace.
    let unread = repository
        .provider_ids_where(ada, &a_and_c, Mark::Unread, true)
        .await?;
    assert_eq!(unread, [mail[0].provider_id.clone()]);
    assert!(
        repository
            .provider_ids_where(grace, &a_and_c, Mark::Unread, true)
            .await?
            .is_empty()
    );

    repository
        .set_mark(ada, &unread, Mark::Unread, false)
        .await?;

    let state = |emails: Vec<Email>| -> Vec<(String, bool)> {
        emails
            .into_iter()
            .map(|email| (email.subject, email.unread))
            .collect()
    };
    let expect = |a: bool| {
        [
            ("a".to_owned(), a),
            ("b".to_owned(), true),
            ("c".to_owned(), false),
        ]
    };
    assert_eq!(
        state(listed(&repository, ada, Folder::Inbox, 10).await?),
        expect(false)
    );
    assert_eq!(
        state(listed(&repository, grace, Folder::Inbox, 10).await?),
        expect(true)
    );

    // The label goes with the flag, and the folder's others stay.
    let thread = repository
        .thread(ada, a_and_c[0])
        .await?
        .ok_or_else(|| anyhow::anyhow!("no thread"))?;
    let labels = thread
        .iter()
        .find(|(email, _)| email.id == a_and_c[0])
        .and_then(|(_, labels)| labels.clone());
    assert_eq!(labels, Some(vec!["INBOX".to_owned()]));

    // And back: both of the two are read by now.
    let mut read = repository
        .provider_ids_where(ada, &a_and_c, Mark::Unread, false)
        .await?;
    read.sort();
    assert_eq!(
        read,
        [mail[0].provider_id.clone(), mail[2].provider_id.clone()]
    );
    repository
        .set_mark(ada, &unread, Mark::Unread, true)
        .await?;
    assert_eq!(
        state(listed(&repository, ada, Folder::Inbox, 10).await?),
        expect(true)
    );
    let thread = repository
        .thread(ada, a_and_c[0])
        .await?
        .ok_or_else(|| anyhow::anyhow!("no thread"))?;
    assert_eq!(
        thread[0].1,
        Some(vec!["INBOX".to_owned(), "UNREAD".to_owned()])
    );

    // A row whose labels were never kept does not gain a lone one.
    sqlx::query("UPDATE emails SET labels = NULL WHERE owner_id = $1")
        .bind(ada.0)
        .execute(&pool)
        .await?;
    repository.set_mark(ada, &read, Mark::Unread, true).await?;
    let known: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM emails WHERE owner_id = $1 AND labels IS NOT NULL",
    )
    .bind(ada.0)
    .fetch_one(&pool)
    .await?;
    assert_eq!(known, 0);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_conversations_unread_messages_are_those_shown_with_it(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    let mail = [
        in_thread("new", at(-1)?, &["INBOX", "UNREAD"], "t-1", "Ada"),
        in_thread("old", at(-9)?, &["INBOX", "UNREAD"], "t-1", "Ada"),
        in_thread("seen", at(-8)?, &["INBOX"], "t-1", "Ada"),
        in_thread("junk", at(-7)?, &["SPAM", "UNREAD"], "t-1", "Mallory"),
        in_thread("binned", at(-6)?, &["TRASH", "UNREAD"], "t-1", "Ada"),
        in_thread("other", at(-5)?, &["INBOX", "UNREAD"], "t-2", "Ada"),
    ];
    // Both have conversations with the same Gmail ids.
    repository.insert_new(ada, &mail).await?;
    repository.insert_new(grace, &mail).await?;

    for (folder, shown) in [
        (Folder::Inbox, vec!["id-new", "id-old"]),
        (Folder::Spam, vec!["id-junk"]),
        (Folder::Trash, vec!["id-binned"]),
    ] {
        let row = listed(&repository, ada, folder, 1).await?[0].id;

        let mut unread = repository
            .in_conversations_where(ada, &[row], Mark::Unread, true)
            .await?;
        unread.sort();

        assert_eq!(unread, shown, "{folder:?}");
        assert!(
            repository
                .in_conversations_where(grace, &[row], Mark::Unread, true)
                .await?
                .is_empty()
        );
    }
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_star_is_a_label_and_leaves_the_read_state_alone(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    let mail = [
        in_thread("new", at(-1)?, &["INBOX", "UNREAD"], "t-1", "Ada"),
        in_thread("old", at(-9)?, &["INBOX", "STARRED"], "t-1", "Ada"),
    ];
    repository.insert_new(ada, &mail).await?;
    repository.insert_new(grace, &mail).await?;
    let state = async |owner| -> anyhow::Result<(bool, bool)> {
        let inbox = repository.list(owner, Folder::Inbox, 10).await?;
        Ok((inbox[0].starred, inbox[0].unread))
    };
    let row = [repository.list(ada, Folder::Inbox, 1).await?[0].latest.id];

    // The newest is not starred; the conversation is, by the older one.
    let plain = repository
        .provider_ids_where(ada, &row, Mark::Starred, false)
        .await?;
    assert_eq!(plain, ["id-new"]);
    let starred = repository
        .in_conversations_where(ada, &row, Mark::Starred, true)
        .await?;
    assert_eq!(starred, ["id-old"]);
    assert_eq!(state(ada).await?, (true, true));

    repository
        .set_mark(ada, &starred, Mark::Starred, false)
        .await?;
    assert_eq!(state(ada).await?, (false, true));
    assert_eq!(state(grace).await?, (true, true));

    repository
        .set_mark(ada, &plain, Mark::Starred, true)
        .await?;
    assert_eq!(state(ada).await?, (true, true));
    assert_eq!(repository.list(ada, Folder::Starred, 10).await?.len(), 1);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn trashed_mail_leaves_its_folder_and_keeps_its_other_labels(
    pool: PgPool,
) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = repository(pool.clone());
    let mail = [
        in_thread("new", at(-1)?, &["INBOX", "UNREAD"], "t-1", "Ada"),
        in_thread("old", at(-9)?, &["SENT", "STARRED"], "t-1", "Ada"),
        in_thread("junk", at(-5)?, &["SPAM"], "t-2", "Mallory"),
    ];
    repository.insert_new(ada, &mail).await?;
    repository.insert_new(grace, &mail).await?;
    let rows = [
        repository.list(ada, Folder::Inbox, 1).await?[0].latest.id,
        repository.list(ada, Folder::Spam, 1).await?[0].latest.id,
    ];

    let mut kept = repository
        .in_conversations_where(ada, &rows, Mark::Trashed, false)
        .await?;
    kept.sort();
    assert_eq!(kept, ["id-junk", "id-new", "id-old"]);
    repository.set_mark(ada, &kept, Mark::Trashed, true).await?;

    for folder in [Folder::Inbox, Folder::Sent, Folder::Spam, Folder::AllMail] {
        assert!(repository.list(ada, folder, 10).await?.is_empty());
    }
    assert_eq!(repository.list(ada, Folder::Trash, 10).await?.len(), 2);
    assert!(
        repository
            .in_conversations_where(ada, &rows, Mark::Trashed, false)
            .await?
            .is_empty()
    );
    let thread = repository
        .thread(ada, rows[0])
        .await?
        .ok_or_else(|| anyhow::anyhow!("no thread"))?;
    let labels: Vec<_> = thread.into_iter().map(|(_, labels)| labels).collect();
    let some = |labels: &[&str]| Some(labels.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>());
    assert_eq!(
        labels,
        [
            some(&["SENT", "STARRED", "TRASH"]),
            some(&["UNREAD", "TRASH"])
        ]
    );
    // Grace's are hers.
    assert_eq!(repository.list(grace, Folder::Inbox, 10).await?.len(), 1);
    Ok(())
}
