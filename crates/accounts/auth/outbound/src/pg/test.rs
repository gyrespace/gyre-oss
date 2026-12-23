//! Runs against a real Postgres: `#[sqlx::test]` creates a migrated, empty
//! database per test on the server `DATABASE_URL` points at.

use auth_core::models::{AppSignInCode, SessionToken};
use chrono::Duration;
use sqlx::PgPool;

use super::*;

fn ada() -> GoogleIdentity {
    GoogleIdentity {
        subject: "google-subject-1".to_owned(),
        email: "ada@example.com".to_owned(),
        email_verified: true,
        name: "Ada Lovelace".to_owned(),
    }
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn upsert_creates_the_account_once_and_refreshes_its_profile(
    pool: PgPool,
) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);

    let created = repository.upsert_google_user(&ada()).await?;
    let renamed = repository
        .upsert_google_user(&GoogleIdentity {
            email: "ada@new.example.com".to_owned(),
            name: "Ada King".to_owned(),
            ..ada()
        })
        .await?;

    assert_eq!(created.email, "ada@example.com");
    assert_eq!(renamed.id, created.id);
    assert_eq!(renamed.email, "ada@new.example.com");
    assert_eq!(renamed.name, "Ada King");
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn different_google_accounts_get_different_users(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);

    let ada = repository.upsert_google_user(&ada()).await?;
    let grace = repository
        .upsert_google_user(&GoogleIdentity {
            subject: "google-subject-2".to_owned(),
            ..self::ada()
        })
        .await?;

    assert_ne!(ada.id, grace.id);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_session_is_found_until_it_expires(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);
    let user = repository.upsert_google_user(&ada()).await?;
    let hash = SessionToken::generate()?.hash();
    let now = Utc::now();
    let expires_at = now + Duration::hours(1);

    repository
        .create_session(&hash, user.id, expires_at)
        .await?;

    assert_eq!(repository.find_session_user(&hash, now).await?, Some(user));
    assert_eq!(repository.find_session_user(&hash, expires_at).await?, None);

    let other_hash = SessionToken::generate()?.hash();
    assert_eq!(repository.find_session_user(&other_hash, now).await?, None);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn delete_session_removes_only_that_session(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);
    let user = repository.upsert_google_user(&ada()).await?;
    let now = Utc::now();
    let laptop = SessionToken::generate()?.hash();
    let phone = SessionToken::generate()?.hash();
    repository
        .create_session(&laptop, user.id, now + Duration::hours(1))
        .await?;
    repository
        .create_session(&phone, user.id, now + Duration::hours(1))
        .await?;

    repository.delete_session(&laptop).await?;

    assert_eq!(repository.find_session_user(&laptop, now).await?, None);
    assert!(repository.find_session_user(&phone, now).await?.is_some());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn delete_expired_sessions_keeps_live_ones(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool.clone());
    let user = repository.upsert_google_user(&ada()).await?;
    let now = Utc::now();
    let expired = SessionToken::generate()?.hash();
    let live = SessionToken::generate()?.hash();
    repository
        .create_session(&expired, user.id, now - Duration::seconds(1))
        .await?;
    repository
        .create_session(&live, user.id, now + Duration::hours(1))
        .await?;

    repository.delete_expired_sessions(now).await?;

    let remaining = sqlx::query_scalar!(r#"SELECT count(*) AS "count!" FROM sessions"#)
        .fetch_one(&pool)
        .await?;
    assert_eq!(remaining, 1);
    assert!(repository.find_session_user(&live, now).await?.is_some());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_chosen_name_wins_over_googles_and_survives_sign_in(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);
    let ada_user = repository.upsert_google_user(&ada()).await?;
    let token = SessionToken::generate()?;
    let now = Utc::now();
    repository
        .create_session(&token.hash(), ada_user.id, now + Duration::hours(1))
        .await?;

    let renamed = repository
        .set_display_name(ada_user.id, &DisplayName::new("Countess Lovelace")?)
        .await?;
    assert_eq!(
        renamed.map(|user| user.name).as_deref(),
        Some("Countess Lovelace")
    );

    // The session sees it.
    let found = repository.find_session_user(&token.hash(), now).await?;
    assert_eq!(
        found.map(|user| user.name).as_deref(),
        Some("Countess Lovelace")
    );

    // Google's name changes at the next sign-in; the chosen one stays.
    let signed_in_again = repository
        .upsert_google_user(&GoogleIdentity {
            name: "Ada King".to_owned(),
            ..ada()
        })
        .await?;
    assert_eq!(signed_in_again.name, "Countess Lovelace");
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn renaming_touches_only_that_user(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);
    let ada_user = repository.upsert_google_user(&ada()).await?;
    let grace = repository
        .upsert_google_user(&GoogleIdentity {
            subject: "google-subject-2".to_owned(),
            email: "grace@example.com".to_owned(),
            name: "Grace Hopper".to_owned(),
            ..ada()
        })
        .await?;

    repository
        .set_display_name(ada_user.id, &DisplayName::new("Countess Lovelace")?)
        .await?;

    let grace_again = repository
        .upsert_google_user(&GoogleIdentity {
            subject: "google-subject-2".to_owned(),
            email: "grace@example.com".to_owned(),
            name: "Grace Hopper".to_owned(),
            ..ada()
        })
        .await?;
    assert_eq!(grace_again.id, grace.id);
    assert_eq!(grace_again.name, "Grace Hopper");

    let nobody = repository
        .set_display_name(UserId(Uuid::now_v7()), &DisplayName::new("Nobody")?)
        .await?;
    assert_eq!(nobody, None);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_picture_is_stored_replaced_and_removed(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);
    let ada_user = repository.upsert_google_user(&ada()).await?;
    assert_eq!(ada_user.avatar_updated_at, None);
    assert_eq!(repository.avatar(ada_user.id).await?, None);

    let first_at = Utc::now() - Duration::minutes(5);
    let first = Avatar::from_processed_png(b"\x89PNG first".to_vec());
    let user = repository.set_avatar(ada_user.id, &first, first_at).await?;
    assert_eq!(
        user.and_then(|user| user.avatar_updated_at)
            .map(|at| at.timestamp_micros()),
        Some(first_at.timestamp_micros())
    );
    assert_eq!(repository.avatar(ada_user.id).await?, Some(first));

    let second_at = Utc::now();
    let second = Avatar::from_processed_png(b"\x89PNG second".to_vec());
    repository
        .set_avatar(ada_user.id, &second, second_at)
        .await?;
    assert_eq!(repository.avatar(ada_user.id).await?, Some(second));

    // A sign-in reports it too.
    let signed_in = repository.upsert_google_user(&ada()).await?;
    assert_eq!(
        signed_in.avatar_updated_at.map(|at| at.timestamp_micros()),
        Some(second_at.timestamp_micros())
    );

    let removed = repository.remove_avatar(ada_user.id).await?;
    assert_eq!(removed.and_then(|user| user.avatar_updated_at), None);
    assert_eq!(repository.avatar(ada_user.id).await?, None);
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_picture_belongs_to_one_user(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool);
    let ada_user = repository.upsert_google_user(&ada()).await?;
    let grace = repository
        .upsert_google_user(&GoogleIdentity {
            subject: "google-subject-2".to_owned(),
            email: "grace@example.com".to_owned(),
            name: "Grace Hopper".to_owned(),
            ..ada()
        })
        .await?;

    repository
        .set_avatar(
            ada_user.id,
            &Avatar::from_processed_png(b"\x89PNG ada".to_vec()),
            Utc::now(),
        )
        .await?;

    assert_eq!(repository.avatar(grace.id).await?, None);
    let nobody = repository
        .set_avatar(
            UserId(Uuid::now_v7()),
            &Avatar::from_processed_png(b"\x89PNG".to_vec()),
            Utc::now(),
        )
        .await?;
    assert_eq!(nobody, None);
    Ok(())
}

fn grace() -> GoogleIdentity {
    GoogleIdentity {
        subject: "google-subject-2".to_owned(),
        email: "grace@example.com".to_owned(),
        email_verified: true,
        name: "Grace Hopper".to_owned(),
    }
}

/// How many rows in the tables that hold a person's data belong to `user`.
async fn rows_of(pool: &PgPool, user: UserId) -> anyhow::Result<i64> {
    let count = sqlx::query_scalar!(
        r#"
        SELECT (SELECT count(*) FROM users WHERE id = $1)
             + (SELECT count(*) FROM sessions WHERE user_id = $1)
             + (SELECT count(*) FROM user_avatars WHERE user_id = $1)
             + (SELECT count(*) FROM notes WHERE owner_id = $1)
             + (SELECT count(*) FROM emails WHERE owner_id = $1)
             + (SELECT count(*) FROM email_imports WHERE owner_id = $1)
             + (SELECT count(*) FROM email_labels WHERE owner_id = $1)
          AS "rows!"
        "#,
        user.0,
    )
    .fetch_one(pool)
    .await?;
    Ok(count)
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn deleting_a_user_removes_everything_of_theirs_and_nothing_else(
    pool: PgPool,
) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool.clone());
    let ada_user = repository.upsert_google_user(&ada()).await?;
    let grace_user = repository.upsert_google_user(&grace()).await?;

    for user in [ada_user.id, grace_user.id] {
        let token = SessionToken::generate()?;
        repository
            .create_session(&token.hash(), user, Utc::now() + Duration::hours(1))
            .await?;
        repository
            .set_avatar(
                user,
                &Avatar::from_processed_png(b"\x89PNG".to_vec()),
                Utc::now(),
            )
            .await?;
        sqlx::query!(
            "INSERT INTO notes (title, body, owner_id) VALUES ('a note', 'text', $1)",
            user.0,
        )
        .execute(&pool)
        .await?;
    }
    assert_eq!(rows_of(&pool, ada_user.id).await?, 4);

    repository.delete_user(ada_user.id).await?;

    assert_eq!(rows_of(&pool, ada_user.id).await?, 0);
    assert_eq!(rows_of(&pool, grace_user.id).await?, 4);

    // Deleting someone who is gone succeeds.
    repository.delete_user(ada_user.id).await?;
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn every_table_that_refers_to_a_user_is_emptied_with_them(
    pool: PgPool,
) -> anyhow::Result<()> {
    // A new table holding someone's data must go with their account: its
    // reference to `users` has to be ON DELETE CASCADE ('c').
    let references = sqlx::query!(
        r#"
        SELECT conrelid::regclass::text AS "table!", confdeltype::text AS "on_delete!"
        FROM pg_constraint
        WHERE contype = 'f' AND confrelid = 'users'::regclass
        ORDER BY 1
        "#,
    )
    .fetch_all(&pool)
    .await?;

    let tables: Vec<&str> = references.iter().map(|row| row.table.as_str()).collect();
    assert_eq!(
        tables,
        [
            "app_sign_ins",
            "email_imports",
            "email_labels",
            "emails",
            "notes",
            "sessions",
            "user_avatars"
        ]
    );
    for row in &references {
        assert_eq!(
            row.on_delete, "c",
            "{} must be ON DELETE CASCADE",
            row.table
        );
    }
    Ok(())
}

fn challenge() -> anyhow::Result<AppChallenge> {
    AppChallenge::parse("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        .ok_or_else(|| anyhow::anyhow!("the example challenge is well formed"))
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn an_app_sign_in_can_be_taken_once(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool.clone());
    let user = repository.upsert_google_user(&ada()).await?;
    let code = AppSignInCode::generate()?.hash();
    let expires_at = Utc::now() + Duration::minutes(2);
    repository
        .create_app_sign_in(&code, user.id, &challenge()?, expires_at)
        .await?;

    let taken = repository
        .take_app_sign_in(&code)
        .await?
        .ok_or_else(|| anyhow::anyhow!("the sign-in was not found"))?;
    let again = repository.take_app_sign_in(&code).await?;

    assert_eq!(taken.user, user.id);
    assert_eq!(taken.challenge, challenge()?);
    assert_eq!(
        taken.expires_at.timestamp_micros(),
        expires_at.timestamp_micros()
    );
    assert!(again.is_none());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn only_the_hash_of_an_app_code_is_stored(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool.clone());
    let user = repository.upsert_google_user(&ada()).await?;
    let code = AppSignInCode::generate()?;
    repository
        .create_app_sign_in(
            &code.hash(),
            user.id,
            &challenge()?,
            Utc::now() + Duration::minutes(2),
        )
        .await?;

    let stored = sqlx::query_scalar!("SELECT code_hash FROM app_sign_ins")
        .fetch_one(&pool)
        .await?;

    assert_eq!(stored, code.hash().0.to_vec());
    assert_ne!(stored, code.as_str().as_bytes());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn delete_expired_app_sign_ins_keeps_waiting_ones(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool.clone());
    let user = repository.upsert_google_user(&ada()).await?;
    let now = Utc::now();
    let expired = AppSignInCode::generate()?.hash();
    let waiting = AppSignInCode::generate()?.hash();
    repository
        .create_app_sign_in(&expired, user.id, &challenge()?, now - Duration::seconds(1))
        .await?;
    repository
        .create_app_sign_in(&waiting, user.id, &challenge()?, now + Duration::minutes(2))
        .await?;

    repository.delete_expired_app_sign_ins(now).await?;

    assert!(repository.take_app_sign_in(&expired).await?.is_none());
    assert!(repository.take_app_sign_in(&waiting).await?.is_some());
    Ok(())
}

#[sqlx::test(migrator = "gyre_db_client::MIGRATOR")]
async fn a_malformed_challenge_is_refused_by_the_table(pool: PgPool) -> anyhow::Result<()> {
    let repository = PgAuthRepository::new(pool.clone());
    let user = repository.upsert_google_user(&ada()).await?;
    let code = AppSignInCode::generate()?.hash();

    let inserted = sqlx::query!(
        "INSERT INTO app_sign_ins (code_hash, user_id, challenge, expires_at) VALUES ($1, $2, 'not a challenge', now())",
        code.0.as_slice(),
        user.id.0,
    )
    .execute(&pool)
    .await;

    assert!(inserted.is_err());
    Ok(())
}
