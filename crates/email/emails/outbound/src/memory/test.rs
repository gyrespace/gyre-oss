use chrono::{Duration, TimeZone};
use uuid::Uuid;

use super::*;

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + seconds, 0)
        .single()
        .expect("valid timestamp")
}

fn a_user() -> UserId {
    UserId(Uuid::now_v7())
}

fn access(token: &str, expires_at: DateTime<Utc>) -> MailAccess {
    MailAccess {
        token: MailAccessToken::new(token),
        expires_at,
    }
}

fn held_keys(store: &InMemoryMailAccessStore) -> usize {
    store.keys.lock().expect("store lock").len()
}

#[tokio::test]
async fn a_key_is_returned_to_its_owner_only() {
    let store = InMemoryMailAccessStore::new();
    let ada = a_user();
    store.put(ada, access("ada-key", at(3600)), at(0)).await;

    assert_eq!(
        store.get(ada, at(1)).await,
        Some(MailAccessToken::new("ada-key"))
    );
    assert_eq!(store.get(a_user(), at(1)).await, None);
}

#[tokio::test]
async fn a_key_stops_working_the_moment_it_expires_and_is_dropped() {
    let store = InMemoryMailAccessStore::new();
    let ada = a_user();
    store.put(ada, access("ada-key", at(3600)), at(0)).await;

    assert!(store.get(ada, at(3599)).await.is_some());
    assert_eq!(store.get(ada, at(3600)).await, None);
    assert_eq!(held_keys(&store), 0);
}

#[tokio::test]
async fn connecting_again_replaces_the_key() {
    let store = InMemoryMailAccessStore::new();
    let ada = a_user();
    store.put(ada, access("old-key", at(3600)), at(0)).await;

    store.put(ada, access("new-key", at(7200)), at(3000)).await;

    assert_eq!(
        store.get(ada, at(3700)).await,
        Some(MailAccessToken::new("new-key"))
    );
}

#[tokio::test]
async fn removing_disconnects_only_that_owner() {
    let store = InMemoryMailAccessStore::new();
    let ada = a_user();
    let grace = a_user();
    store.put(ada, access("ada-key", at(3600)), at(0)).await;
    store.put(grace, access("grace-key", at(3600)), at(0)).await;

    store.remove(ada).await;
    store.remove(a_user()).await;

    assert_eq!(store.get(ada, at(1)).await, None);
    assert!(store.get(grace, at(1)).await.is_some());
}

#[tokio::test]
async fn expired_keys_of_people_who_never_return_are_swept_out() {
    let store = InMemoryMailAccessStore::new();
    for _ in 0..3 {
        store.put(a_user(), access("stale", at(3600)), at(0)).await;
    }
    assert_eq!(held_keys(&store), 3);

    // Someone signs in after the others' keys have expired.
    let now = at(3600) + Duration::seconds(1);
    store
        .put(a_user(), access("fresh", now + Duration::hours(1)), now)
        .await;

    assert_eq!(held_keys(&store), 1);
}
