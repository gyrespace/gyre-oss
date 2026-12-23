//! Accounts and sessions stored in GyreDB (PostgreSQL).

use anyhow::Context;
use auth_core::{
    models::{
        AppChallenge, AppSignInCodeHash, Avatar, DisplayName, GoogleIdentity, PendingAppSignIn,
        SessionTokenHash, User,
    },
    ports::AuthRepository,
};
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use user_id::UserId;
use uuid::Uuid;

#[cfg(test)]
mod test;

/// [`AuthRepository`] backed by the `users` and `sessions` tables.
#[derive(Clone)]
pub struct PgAuthRepository {
    pool: PgPool,
}

impl PgAuthRepository {
    /// Create a repository that queries through `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// The columns of `users` the application reads.
struct UserRow {
    id: Uuid,
    email: String,
    name: String,
    avatar_updated_at: Option<DateTime<Utc>>,
}

impl From<UserRow> for User {
    fn from(row: UserRow) -> Self {
        Self {
            id: UserId(row.id),
            email: row.email,
            name: row.name,
            avatar_updated_at: row.avatar_updated_at,
        }
    }
}

impl PgAuthRepository {
    /// The user with this id, as the app shows them.
    async fn find_user(&self, user: UserId) -> anyhow::Result<Option<User>> {
        let row = sqlx::query_as!(
            UserRow,
            r#"
            SELECT users.id, users.email, COALESCE(users.display_name, users.name) AS "name!",
                   user_avatars.updated_at AS "avatar_updated_at?"
            FROM users
            LEFT JOIN user_avatars ON user_avatars.user_id = users.id
            WHERE users.id = $1
            "#,
            user.0,
        )
        .fetch_optional(&self.pool)
        .await
        .context("failed to look up user")?;

        Ok(row.map(User::from))
    }
}

impl AuthRepository for PgAuthRepository {
    async fn upsert_google_user(&self, identity: &GoogleIdentity) -> anyhow::Result<User> {
        let row = sqlx::query_as!(
            UserRow,
            r#"
            WITH upserted AS (
                INSERT INTO users (google_subject, email, name)
                VALUES ($1, $2, $3)
                ON CONFLICT (google_subject)
                DO UPDATE SET email = EXCLUDED.email, name = EXCLUDED.name
                RETURNING id, email, name, display_name
            )
            SELECT upserted.id AS "id!", upserted.email AS "email!",
                   COALESCE(upserted.display_name, upserted.name) AS "name!",
                   user_avatars.updated_at AS "avatar_updated_at?"
            FROM upserted
            LEFT JOIN user_avatars ON user_avatars.user_id = upserted.id
            "#,
            identity.subject,
            identity.email,
            identity.name,
        )
        .fetch_one(&self.pool)
        .await
        .context("failed to upsert user")?;

        Ok(row.into())
    }

    async fn create_session(
        &self,
        token_hash: &SessionTokenHash,
        user: UserId,
        expires_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, $3)",
            token_hash.0.as_slice(),
            user.0,
            expires_at,
        )
        .execute(&self.pool)
        .await
        .context("failed to create session")?;

        Ok(())
    }

    async fn find_session_user(
        &self,
        token_hash: &SessionTokenHash,
        now: DateTime<Utc>,
    ) -> anyhow::Result<Option<User>> {
        let row = sqlx::query_as!(
            UserRow,
            r#"
            SELECT users.id, users.email, COALESCE(users.display_name, users.name) AS "name!",
                   user_avatars.updated_at AS "avatar_updated_at?"
            FROM sessions
            JOIN users ON users.id = sessions.user_id
            LEFT JOIN user_avatars ON user_avatars.user_id = users.id
            WHERE sessions.token_hash = $1 AND sessions.expires_at > $2
            "#,
            token_hash.0.as_slice(),
            now,
        )
        .fetch_optional(&self.pool)
        .await
        .context("failed to look up session")?;

        Ok(row.map(User::from))
    }

    async fn delete_session(&self, token_hash: &SessionTokenHash) -> anyhow::Result<()> {
        sqlx::query!(
            "DELETE FROM sessions WHERE token_hash = $1",
            token_hash.0.as_slice(),
        )
        .execute(&self.pool)
        .await
        .context("failed to delete session")?;

        Ok(())
    }

    async fn set_display_name(
        &self,
        user: UserId,
        name: &DisplayName,
    ) -> anyhow::Result<Option<User>> {
        let updated = sqlx::query!(
            "UPDATE users SET display_name = $2 WHERE id = $1",
            user.0,
            name.as_str(),
        )
        .execute(&self.pool)
        .await
        .context("failed to set display name")?;

        if updated.rows_affected() == 0 {
            return Ok(None);
        }

        self.find_user(user).await
    }

    async fn set_avatar(
        &self,
        user: UserId,
        avatar: &Avatar,
        at: DateTime<Utc>,
    ) -> anyhow::Result<Option<User>> {
        // Inserting for an account that is gone fails its foreign key, so
        // check first; the cascade removes the picture with the account.
        if self.find_user(user).await?.is_none() {
            return Ok(None);
        }

        sqlx::query!(
            r#"
            INSERT INTO user_avatars (user_id, image, updated_at)
            VALUES ($1, $2, $3)
            ON CONFLICT (user_id) DO UPDATE SET image = EXCLUDED.image, updated_at = EXCLUDED.updated_at
            "#,
            user.0,
            avatar.png(),
            at,
        )
        .execute(&self.pool)
        .await
        .context("failed to store profile picture")?;

        self.find_user(user).await
    }

    async fn avatar(&self, user: UserId) -> anyhow::Result<Option<Avatar>> {
        let image =
            sqlx::query_scalar!("SELECT image FROM user_avatars WHERE user_id = $1", user.0,)
                .fetch_optional(&self.pool)
                .await
                .context("failed to read profile picture")?;

        Ok(image.map(Avatar::from_processed_png))
    }

    async fn remove_avatar(&self, user: UserId) -> anyhow::Result<Option<User>> {
        sqlx::query!("DELETE FROM user_avatars WHERE user_id = $1", user.0)
            .execute(&self.pool)
            .await
            .context("failed to remove profile picture")?;

        self.find_user(user).await
    }

    async fn delete_user(&self, user: UserId) -> anyhow::Result<()> {
        // Every table that holds something of theirs refers to `users` with
        // ON DELETE CASCADE, so this one statement removes it all.
        sqlx::query!("DELETE FROM users WHERE id = $1", user.0)
            .execute(&self.pool)
            .await
            .context("failed to delete a user")?;

        Ok(())
    }

    async fn create_app_sign_in(
        &self,
        code_hash: &AppSignInCodeHash,
        user: UserId,
        challenge: &AppChallenge,
        expires_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO app_sign_ins (code_hash, user_id, challenge, expires_at)
            VALUES ($1, $2, $3, $4)
            "#,
            code_hash.0.as_slice(),
            user.0,
            challenge.as_str(),
            expires_at,
        )
        .execute(&self.pool)
        .await
        .context("failed to keep an app sign-in")?;

        Ok(())
    }

    async fn take_app_sign_in(
        &self,
        code_hash: &AppSignInCodeHash,
    ) -> anyhow::Result<Option<PendingAppSignIn>> {
        // DELETE ... RETURNING: of two requests with the same code, only one
        // gets the row.
        let row = sqlx::query!(
            r#"
            DELETE FROM app_sign_ins
            WHERE code_hash = $1
            RETURNING user_id, challenge, expires_at
            "#,
            code_hash.0.as_slice(),
        )
        .fetch_optional(&self.pool)
        .await
        .context("failed to take an app sign-in")?;

        row.map(|row| {
            let challenge = AppChallenge::parse(&row.challenge)
                .context("a stored app sign-in has a malformed challenge")?;

            Ok(PendingAppSignIn {
                user: UserId(row.user_id),
                challenge,
                expires_at: row.expires_at,
            })
        })
        .transpose()
    }

    async fn delete_expired_app_sign_ins(&self, now: DateTime<Utc>) -> anyhow::Result<()> {
        sqlx::query!("DELETE FROM app_sign_ins WHERE expires_at <= $1", now)
            .execute(&self.pool)
            .await
            .context("failed to delete expired app sign-ins")?;

        Ok(())
    }

    async fn delete_expired_sessions(&self, now: DateTime<Utc>) -> anyhow::Result<()> {
        sqlx::query!("DELETE FROM sessions WHERE expires_at <= $1", now)
            .execute(&self.pool)
            .await
            .context("failed to delete expired sessions")?;

        Ok(())
    }
}
