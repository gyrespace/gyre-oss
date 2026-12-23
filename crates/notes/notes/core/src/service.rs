//! The notes service implementation.

use user_id::UserId;

use crate::models::{NewNote, Note, NoteError, NoteId};
use crate::ports::{NoteRepository, NoteService};

#[cfg(test)]
mod test;

/// How many notes the list returns. The list is not paginated yet, so this
/// bounds the response size.
pub const MAX_LISTED_NOTES: u32 = 100;

/// The notes service, generic over its storage so tests can swap in a fake.
pub struct NoteServiceImpl<R> {
    repository: R,
}

impl<R> NoteServiceImpl<R> {
    /// Create a service that stores notes in `repository`.
    pub fn new(repository: R) -> Self {
        Self { repository }
    }
}

impl<R: NoteRepository> NoteService for NoteServiceImpl<R> {
    #[tracing::instrument(skip(self))]
    async fn list_notes(&self, owner: UserId) -> Result<Vec<Note>, NoteError> {
        let notes = self.repository.list_recent(owner, MAX_LISTED_NOTES).await?;
        Ok(notes)
    }

    #[tracing::instrument(skip(self, note))]
    async fn create_note(&self, owner: UserId, note: NewNote) -> Result<Note, NoteError> {
        let stored = self.repository.insert(owner, &note).await?;
        Ok(stored)
    }

    #[tracing::instrument(skip(self))]
    async fn delete_note(&self, owner: UserId, id: NoteId) -> Result<(), NoteError> {
        let deleted = self.repository.delete(owner, id).await?;

        if !deleted {
            return Err(NoteError::NotFound);
        }

        Ok(())
    }
}
