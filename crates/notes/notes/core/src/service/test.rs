use std::sync::Mutex;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::*;
use crate::models::{MAX_BODY_CHARS, MAX_TITLE_CHARS};

/// In-memory stand-in for the Postgres repository: each note with its owner.
#[derive(Default)]
struct FakeRepository {
    notes: Mutex<Vec<(UserId, Note)>>,
}

impl FakeRepository {
    fn lock(&self) -> anyhow::Result<std::sync::MutexGuard<'_, Vec<(UserId, Note)>>> {
        self.notes
            .lock()
            .map_err(|_| anyhow::anyhow!("fake repository lock poisoned"))
    }
}

impl NoteRepository for FakeRepository {
    async fn list_recent(&self, owner: UserId, limit: u32) -> anyhow::Result<Vec<Note>> {
        let notes = self.lock()?;
        Ok(notes
            .iter()
            .rev()
            .filter(|(note_owner, _)| *note_owner == owner)
            .take(limit as usize)
            .map(|(_, note)| note.clone())
            .collect())
    }

    async fn insert(&self, owner: UserId, note: &NewNote) -> anyhow::Result<Note> {
        let stored = Note {
            id: NoteId(Uuid::now_v7()),
            title: note.title().to_owned(),
            body: note.body().to_owned(),
            created_at: DateTime::<Utc>::UNIX_EPOCH,
        };
        self.lock()?.push((owner, stored.clone()));
        Ok(stored)
    }

    async fn delete(&self, owner: UserId, id: NoteId) -> anyhow::Result<bool> {
        let mut notes = self.lock()?;
        let before = notes.len();
        notes.retain(|(note_owner, note)| !(*note_owner == owner && note.id == id));
        Ok(notes.len() != before)
    }
}

fn a_user() -> UserId {
    UserId(Uuid::now_v7())
}

#[test]
fn new_note_trims_the_title_and_keeps_the_body() {
    let note = NewNote::new("  Groceries \n", " milk\n").expect("valid note");

    assert_eq!(note.title(), "Groceries");
    assert_eq!(note.body(), " milk\n");
}

#[test]
fn new_note_rejects_a_blank_title() {
    assert!(matches!(
        NewNote::new("   ", "body"),
        Err(NoteError::EmptyTitle)
    ));
}

#[test]
fn new_note_counts_characters_not_bytes() {
    let longest_title = "é".repeat(MAX_TITLE_CHARS);
    assert!(NewNote::new(&longest_title, "").is_ok());

    let too_long_title = "é".repeat(MAX_TITLE_CHARS + 1);
    assert!(matches!(
        NewNote::new(&too_long_title, ""),
        Err(NoteError::TitleTooLong)
    ));

    let too_long_body = "é".repeat(MAX_BODY_CHARS + 1);
    assert!(matches!(
        NewNote::new("title", &too_long_body),
        Err(NoteError::BodyTooLong)
    ));
}

#[tokio::test]
async fn created_notes_are_listed_newest_first() {
    let service = NoteServiceImpl::new(FakeRepository::default());
    let ada = a_user();

    let first = service
        .create_note(ada, NewNote::new("first", "").expect("valid note"))
        .await
        .expect("create first");
    let second = service
        .create_note(ada, NewNote::new("second", "").expect("valid note"))
        .await
        .expect("create second");

    let listed = service.list_notes(ada).await.expect("list notes");

    assert_eq!(listed, vec![second, first]);
}

#[tokio::test]
async fn a_user_lists_only_their_own_notes() {
    let service = NoteServiceImpl::new(FakeRepository::default());
    let ada = a_user();
    let grace = a_user();

    let adas_note = service
        .create_note(ada, NewNote::new("ada's", "").expect("valid note"))
        .await
        .expect("create ada's note");
    service
        .create_note(grace, NewNote::new("grace's", "").expect("valid note"))
        .await
        .expect("create grace's note");

    assert_eq!(
        service.list_notes(ada).await.expect("list notes"),
        vec![adas_note]
    );
}

#[tokio::test]
async fn deleting_a_note_removes_it() {
    let service = NoteServiceImpl::new(FakeRepository::default());
    let ada = a_user();
    let note = service
        .create_note(ada, NewNote::new("to delete", "").expect("valid note"))
        .await
        .expect("create note");

    service
        .delete_note(ada, note.id)
        .await
        .expect("delete note");

    assert_eq!(service.list_notes(ada).await.expect("list notes"), vec![]);
}

#[tokio::test]
async fn deleting_a_missing_note_is_not_found() {
    let service = NoteServiceImpl::new(FakeRepository::default());

    let result = service.delete_note(a_user(), NoteId(Uuid::now_v7())).await;

    assert!(matches!(result, Err(NoteError::NotFound)));
}

#[tokio::test]
async fn deleting_someone_elses_note_is_not_found_and_leaves_it() {
    let service = NoteServiceImpl::new(FakeRepository::default());
    let ada = a_user();
    let grace = a_user();
    let adas_note = service
        .create_note(ada, NewNote::new("ada's", "").expect("valid note"))
        .await
        .expect("create note");

    let result = service.delete_note(grace, adas_note.id).await;

    assert!(matches!(result, Err(NoteError::NotFound)));
    assert_eq!(
        service.list_notes(ada).await.expect("list notes"),
        vec![adas_note]
    );
}
