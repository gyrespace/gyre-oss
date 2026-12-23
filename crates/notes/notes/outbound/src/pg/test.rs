//! Runs against a real Postgres: `#[sqlx::test]` creates a migrated, empty
//! database per test on the server `DATABASE_URL` points at.

use sqlx::PgPool;
use uuid::Uuid;

use super::*;

/// Notes reference `users`, so each test owner needs a row there.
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

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn inserted_notes_are_listed_newest_first(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = PgNoteRepository::new(pool);

    let first = repository
        .insert(ada, &NewNote::new("first", "one")?)
        .await?;
    let second = repository
        .insert(ada, &NewNote::new("second", "two")?)
        .await?;

    assert_eq!(second.title, "second");
    assert_eq!(second.body, "two");
    assert_eq!(repository.list_recent(ada, 10).await?, vec![second, first]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn list_recent_honours_the_limit(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = PgNoteRepository::new(pool);

    repository.insert(ada, &NewNote::new("first", "")?).await?;
    let second = repository.insert(ada, &NewNote::new("second", "")?).await?;

    assert_eq!(repository.list_recent(ada, 1).await?, vec![second]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_user_lists_only_their_own_notes(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = PgNoteRepository::new(pool);

    let adas_note = repository.insert(ada, &NewNote::new("ada's", "")?).await?;
    let graces_note = repository
        .insert(grace, &NewNote::new("grace's", "")?)
        .await?;

    assert_eq!(repository.list_recent(ada, 10).await?, vec![adas_note]);
    assert_eq!(repository.list_recent(grace, 10).await?, vec![graces_note]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_note_without_an_owner_is_refused(pool: PgPool) -> anyhow::Result<()> {
    let refused = sqlx::query!("INSERT INTO notes (title, body) VALUES ('no one', '')")
        .execute(&pool)
        .await;

    assert!(refused.is_err());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn delete_reports_whether_a_note_existed(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let repository = PgNoteRepository::new(pool);
    let note = repository
        .insert(ada, &NewNote::new("to delete", "")?)
        .await?;

    assert!(repository.delete(ada, note.id).await?);
    assert!(!repository.delete(ada, note.id).await?);
    assert!(!repository.delete(ada, NoteId(Uuid::now_v7())).await?);
    assert_eq!(repository.list_recent(ada, 10).await?, vec![]);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn delete_never_removes_someone_elses_note(pool: PgPool) -> anyhow::Result<()> {
    let ada = a_user(&pool, "ada").await?;
    let grace = a_user(&pool, "grace").await?;
    let repository = PgNoteRepository::new(pool);
    let adas_note = repository.insert(ada, &NewNote::new("ada's", "")?).await?;

    assert!(!repository.delete(grace, adas_note.id).await?);
    assert_eq!(repository.list_recent(ada, 10).await?, vec![adas_note]);
    Ok(())
}
