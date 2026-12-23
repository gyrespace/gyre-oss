//! Note models, commands and errors.

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Longest accepted title, in characters.
pub const MAX_TITLE_CHARS: usize = 200;

/// Longest accepted body, in characters.
pub const MAX_BODY_CHARS: usize = 10_000;

/// Identifies one note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteId(pub Uuid);

/// A stored note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The note's id, assigned when it is stored.
    pub id: NoteId,
    /// Short, non-empty title.
    pub title: String,
    /// Free-form text; may be empty.
    pub body: String,
    /// When the note was stored.
    pub created_at: DateTime<Utc>,
}

/// A note that passed validation and is ready to store.
///
/// The only way to build one is [`NewNote::new`], so holding a `NewNote`
/// proves its title and body are within the limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNote {
    title: String,
    body: String,
}

impl NewNote {
    /// Validate a title and body supplied by a caller.
    ///
    /// The title is trimmed and must then be non-empty and at most
    /// [`MAX_TITLE_CHARS`] characters. The body is stored as given and may be
    /// at most [`MAX_BODY_CHARS`] characters.
    pub fn new(title: &str, body: &str) -> Result<Self, NoteError> {
        let title = title.trim();

        if title.is_empty() {
            return Err(NoteError::EmptyTitle);
        }

        if title.chars().count() > MAX_TITLE_CHARS {
            return Err(NoteError::TitleTooLong);
        }

        if body.chars().count() > MAX_BODY_CHARS {
            return Err(NoteError::BodyTooLong);
        }

        Ok(Self {
            title: title.to_owned(),
            body: body.to_owned(),
        })
    }

    /// The validated, trimmed title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The validated body.
    pub fn body(&self) -> &str {
        &self.body
    }
}

/// Why a note operation failed.
#[derive(Debug, thiserror::Error)]
pub enum NoteError {
    /// The title was empty after trimming.
    #[error("title must not be empty")]
    EmptyTitle,

    /// The title was longer than [`MAX_TITLE_CHARS`].
    #[error("title must be at most {MAX_TITLE_CHARS} characters")]
    TitleTooLong,

    /// The body was longer than [`MAX_BODY_CHARS`].
    #[error("body must be at most {MAX_BODY_CHARS} characters")]
    BodyTooLong,

    /// No note has the requested id.
    #[error("note not found")]
    NotFound,

    /// Storage or another dependency failed. The cause is for logs, never for
    /// callers.
    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}
