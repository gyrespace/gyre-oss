//! The notes HTTP API.
//!
//! - `GET /` lists the most recent notes.
//! - `POST /` creates a note.
//! - `DELETE /{id}` deletes a note.
//!
//! Paths are relative to wherever the composition root nests this router; the
//! OpenAPI annotations below name the public `/notes` paths.
//!
//! Every route acts for the signed-in user. The composition root must wrap
//! this router in the auth middleware, which puts the caller's `UserId` in
//! the request extensions. Without it the `Extension<UserId>` extractor fails
//! every request with a 500, so a missing guard cannot expose notes.

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    extract::{
        Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::StatusCode,
    routing::{delete, get},
};
use chrono::{DateTime, Utc};
use model_error_response::ErrorResponse;
use notes_core::{
    models::{NewNote, Note, NoteId},
    ports::NoteService,
};
use serde::{Deserialize, Serialize};
use user_id::UserId;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::NoteApiError;

#[cfg(test)]
mod test;

/// Shared state for the notes handlers.
pub struct NotesRouterState<S> {
    service: Arc<S>,
}

impl<S> Clone for NotesRouterState<S> {
    fn clone(&self) -> Self {
        Self {
            service: Arc::clone(&self.service),
        }
    }
}

impl<S: NoteService> NotesRouterState<S> {
    /// Build the state from a notes service.
    pub fn new(service: S) -> Self {
        Self {
            service: Arc::new(service),
        }
    }
}

/// Build the notes router. Nest it under `/notes`.
pub fn notes_router<S, T>(state: NotesRouterState<S>) -> Router<T>
where
    S: NoteService,
    T: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/", get(list_notes::<S>).post(create_note::<S>))
        .route("/{id}", delete(delete_note::<S>))
        .with_state(state)
}

/// A note as the API returns it.
#[derive(Debug, Serialize, ToSchema)]
pub struct NoteResponse {
    /// The note's id.
    pub id: Uuid,
    /// The note's title.
    pub title: String,
    /// The note's text; may be empty.
    pub body: String,
    /// When the note was created.
    pub created_at: DateTime<Utc>,
}

impl From<Note> for NoteResponse {
    fn from(note: Note) -> Self {
        Self {
            id: note.id.0,
            title: note.title,
            body: note.body,
            created_at: note.created_at,
        }
    }
}

/// The body of a create-note request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateNoteRequest {
    /// Title; surrounding whitespace is trimmed and the rest must be non-empty.
    pub title: String,
    /// Text of the note; may be empty.
    pub body: String,
}

/// List the signed-in user's most recent notes, newest first.
#[utoipa::path(
    get,
    path = "/notes",
    tag = "notes",
    operation_id = "list_notes",
    responses(
        (status = 200, description = "The user's most recent notes, newest first", body = [NoteResponse]),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn list_notes<S: NoteService>(
    State(state): State<NotesRouterState<S>>,
    Extension(owner): Extension<UserId>,
) -> Result<Json<Vec<NoteResponse>>, NoteApiError> {
    let notes = state.service.list_notes(owner).await?;

    Ok(Json(notes.into_iter().map(NoteResponse::from).collect()))
}

/// Create a note for the signed-in user.
#[utoipa::path(
    post,
    path = "/notes",
    tag = "notes",
    operation_id = "create_note",
    request_body = CreateNoteRequest,
    responses(
        (status = 201, description = "The created note", body = NoteResponse),
        (status = 400, description = "Malformed request body", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 422, description = "Invalid title or body", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn create_note<S: NoteService>(
    State(state): State<NotesRouterState<S>>,
    Extension(owner): Extension<UserId>,
    request: Result<Json<CreateNoteRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<NoteResponse>), NoteApiError> {
    let Json(request) = request?;

    let new_note = NewNote::new(&request.title, &request.body)?;
    let note = state.service.create_note(owner, new_note).await?;

    Ok((StatusCode::CREATED, Json(note.into())))
}

/// Delete one of the signed-in user's notes.
#[utoipa::path(
    delete,
    path = "/notes/{id}",
    tag = "notes",
    operation_id = "delete_note",
    params(("id" = Uuid, Path, description = "Id of the note to delete")),
    responses(
        (status = 204, description = "The note was deleted"),
        (status = 400, description = "Malformed note id", body = ErrorResponse),
        (status = 401, description = "No one is signed in", body = ErrorResponse),
        (status = 404, description = "The user has no note with this id", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse),
    )
)]
pub async fn delete_note<S: NoteService>(
    State(state): State<NotesRouterState<S>>,
    Extension(owner): Extension<UserId>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, NoteApiError> {
    let Path(id) = id?;

    state.service.delete_note(owner, NoteId(id)).await?;

    Ok(StatusCode::NO_CONTENT)
}
