//! Ports: the service inbound adapters drive, and the storage it requires.

use std::future::Future;

use user_id::UserId;

use crate::models::{NewNote, Note, NoteError, NoteId};

/// The notes use cases. Inbound adapters (HTTP today) call this trait.
///
/// Every operation acts for one `owner`: a user sees and changes only their
/// own notes.
pub trait NoteService: Send + Sync + 'static {
    /// The owner's most recently created notes, newest first.
    fn list_notes(
        &self,
        owner: UserId,
    ) -> impl Future<Output = Result<Vec<Note>, NoteError>> + Send;

    /// Store a new note for the owner and return it with its assigned id and
    /// timestamp.
    fn create_note(
        &self,
        owner: UserId,
        note: NewNote,
    ) -> impl Future<Output = Result<Note, NoteError>> + Send;

    /// Delete one of the owner's notes. Returns [`NoteError::NotFound`] when
    /// the owner has no note with `id`, which is also the answer for a note
    /// that belongs to someone else.
    fn delete_note(
        &self,
        owner: UserId,
        id: NoteId,
    ) -> impl Future<Output = Result<(), NoteError>> + Send;
}

/// Outbound port: where notes are stored.
///
/// Implementations live in `notes_outbound`. They report facts and leave the
/// decisions to the service.
pub trait NoteRepository: Send + Sync + 'static {
    /// Up to `limit` of the owner's notes, newest first.
    fn list_recent(
        &self,
        owner: UserId,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<Note>>> + Send;

    /// Store `note` for the owner, assigning its id and creation time.
    fn insert(
        &self,
        owner: UserId,
        note: &NewNote,
    ) -> impl Future<Output = anyhow::Result<Note>> + Send;

    /// Delete the owner's note with `id`. Returns whether a note was deleted;
    /// a note that belongs to someone else is never deleted.
    fn delete(
        &self,
        owner: UserId,
        id: NoteId,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send;
}
