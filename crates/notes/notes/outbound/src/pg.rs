//! Notes stored in GyreDB (PostgreSQL).

use anyhow::Context;
use chrono::{DateTime, Utc};
use notes_core::{
    models::{NewNote, Note, NoteId},
    ports::NoteRepository,
};
use sqlx::PgPool;
use user_id::UserId;
use uuid::Uuid;

#[cfg(test)]
mod test;

/// [`NoteRepository`] backed by the `notes` table.
#[derive(Clone)]
pub struct PgNoteRepository {
    pool: PgPool,
}

impl PgNoteRepository {
    /// Create a repository that queries through `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// One row of the `notes` table.
struct NoteRow {
    id: Uuid,
    title: String,
    body: String,
    created_at: DateTime<Utc>,
}

impl From<NoteRow> for Note {
    fn from(row: NoteRow) -> Self {
        Self {
            id: NoteId(row.id),
            title: row.title,
            body: row.body,
            created_at: row.created_at,
        }
    }
}

impl NoteRepository for PgNoteRepository {
    async fn list_recent(&self, owner: UserId, limit: u32) -> anyhow::Result<Vec<Note>> {
        let rows = sqlx::query_as!(
            NoteRow,
            r#"
            SELECT id, title, body, created_at
            FROM notes
            WHERE owner_id = $1
            ORDER BY created_at DESC, id DESC
            LIMIT $2
            "#,
            owner.0,
            i64::from(limit),
        )
        .fetch_all(&self.pool)
        .await
        .context("failed to list notes")?;

        Ok(rows.into_iter().map(Note::from).collect())
    }

    async fn insert(&self, owner: UserId, note: &NewNote) -> anyhow::Result<Note> {
        let row = sqlx::query_as!(
            NoteRow,
            r#"
            INSERT INTO notes (owner_id, title, body)
            VALUES ($1, $2, $3)
            RETURNING id, title, body, created_at
            "#,
            owner.0,
            note.title(),
            note.body(),
        )
        .fetch_one(&self.pool)
        .await
        .context("failed to insert note")?;

        Ok(row.into())
    }

    async fn delete(&self, owner: UserId, id: NoteId) -> anyhow::Result<bool> {
        let result = sqlx::query!(
            "DELETE FROM notes WHERE id = $1 AND owner_id = $2",
            id.0,
            owner.0,
        )
        .execute(&self.pool)
        .await
        .context("failed to delete note")?;

        Ok(result.rows_affected() > 0)
    }
}
