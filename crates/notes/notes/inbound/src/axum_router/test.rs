use axum::{
    body::Body,
    http::{Request, header::CONTENT_TYPE},
};
use notes_core::models::NoteError;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;

const NOTE_ID: &str = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
const OWNER_ID: &str = "0193a1b2-0000-7000-8000-00000000000a";
const OTHER_USER_ID: &str = "0193a1b2-0000-7000-8000-00000000000b";

/// A service with fixed answers: it knows one note, owned by [`OWNER_ID`],
/// and stores nothing.
struct FakeService;

fn user(id: &str) -> anyhow::Result<UserId> {
    Ok(UserId(id.parse()?))
}

fn known_note() -> anyhow::Result<Note> {
    Ok(Note {
        id: NoteId(NOTE_ID.parse()?),
        title: "Groceries".to_owned(),
        body: "milk".to_owned(),
        created_at: DateTime::<Utc>::UNIX_EPOCH,
    })
}

impl NoteService for FakeService {
    async fn list_notes(&self, owner: UserId) -> Result<Vec<Note>, NoteError> {
        if owner == user(OWNER_ID)? {
            Ok(vec![known_note()?])
        } else {
            Ok(vec![])
        }
    }

    async fn create_note(&self, _owner: UserId, note: NewNote) -> Result<Note, NoteError> {
        Ok(Note {
            title: note.title().to_owned(),
            body: note.body().to_owned(),
            ..known_note()?
        })
    }

    async fn delete_note(&self, owner: UserId, id: NoteId) -> Result<(), NoteError> {
        if owner == user(OWNER_ID)? && id == known_note()?.id {
            Ok(())
        } else {
            Err(NoteError::NotFound)
        }
    }
}

/// Send one request to `router` and return its status and JSON body
/// (`Value::Null` when the body is empty or not JSON).
async fn send_to(router: Router, request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    let response = router.oneshot(request).await?;

    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    Ok((status, body))
}

/// Send one request as `caller`, the way the auth middleware would deliver it.
async fn send_as(caller: &str, request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    let router: Router =
        notes_router(NotesRouterState::new(FakeService)).layer(Extension(user(caller)?));

    send_to(router, request).await
}

/// Send one request as the note's owner.
async fn send(request: Request<Body>) -> anyhow::Result<(StatusCode, Value)> {
    send_as(OWNER_ID, request).await
}

fn post_json(body: &str) -> anyhow::Result<Request<Body>> {
    Ok(Request::post("/")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))?)
}

#[tokio::test]
async fn list_returns_notes_as_json() -> anyhow::Result<()> {
    let (status, body) = send(Request::get("/").body(Body::empty())?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!([{
            "id": NOTE_ID,
            "title": "Groceries",
            "body": "milk",
            "created_at": "1970-01-01T00:00:00Z",
        }])
    );
    Ok(())
}

#[tokio::test]
async fn create_returns_201_with_the_trimmed_note() -> anyhow::Result<()> {
    let (status, body) = send(post_json(r#"{"title": "  Chores ", "body": "sweep"}"#)?).await?;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["title"], "Chores");
    assert_eq!(body["body"], "sweep");
    Ok(())
}

#[tokio::test]
async fn create_with_a_blank_title_is_422_with_a_json_message() -> anyhow::Result<()> {
    let (status, body) = send(post_json(r#"{"title": "   ", "body": ""}"#)?).await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body, json!({ "message": "title must not be empty" }));
    Ok(())
}

#[tokio::test]
async fn create_with_malformed_json_is_400_with_a_json_message() -> anyhow::Result<()> {
    let (status, body) = send(post_json("{not json")?).await?;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"].is_string());
    Ok(())
}

#[tokio::test]
async fn delete_returns_204_for_a_known_note() -> anyhow::Result<()> {
    let request = Request::delete(format!("/{NOTE_ID}")).body(Body::empty())?;

    let (status, body) = send(request).await?;

    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(body, Value::Null);
    Ok(())
}

#[tokio::test]
async fn delete_returns_404_for_an_unknown_note() -> anyhow::Result<()> {
    let request = Request::delete("/0193a1b2-c3d4-7e5f-8a9b-ffffffffffff").body(Body::empty())?;

    let (status, body) = send(request).await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, json!({ "message": "note not found" }));
    Ok(())
}

#[tokio::test]
async fn delete_with_a_malformed_id_is_400_with_a_json_message() -> anyhow::Result<()> {
    let request = Request::delete("/not-a-uuid").body(Body::empty())?;

    let (status, body) = send(request).await?;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"].is_string());
    Ok(())
}

#[tokio::test]
async fn another_user_does_not_see_the_owners_notes() -> anyhow::Result<()> {
    let (status, body) = send_as(OTHER_USER_ID, Request::get("/").body(Body::empty())?).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([]));
    Ok(())
}

#[tokio::test]
async fn another_user_cannot_delete_the_owners_note() -> anyhow::Result<()> {
    let request = Request::delete(format!("/{NOTE_ID}")).body(Body::empty())?;

    let (status, body) = send_as(OTHER_USER_ID, request).await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, json!({ "message": "note not found" }));
    Ok(())
}

#[tokio::test]
async fn without_the_auth_middleware_every_route_fails_closed() -> anyhow::Result<()> {
    let unguarded = || -> Router { notes_router(NotesRouterState::new(FakeService)) };

    let (list, _) = send_to(unguarded(), Request::get("/").body(Body::empty())?).await?;
    let (create, _) = send_to(unguarded(), post_json(r#"{"title": "x", "body": ""}"#)?).await?;
    let (delete, _) = send_to(
        unguarded(),
        Request::delete(format!("/{NOTE_ID}")).body(Body::empty())?,
    )
    .await?;

    assert_eq!(list, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(create, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(delete, StatusCode::INTERNAL_SERVER_ERROR);
    Ok(())
}
