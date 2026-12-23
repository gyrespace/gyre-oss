//! The keys to connected mailboxes, held in this process's memory.
//!
//! Nothing here touches disk or the database. A restart forgets every key,
//! and each person reconnects by signing in again. That also means the keys
//! are not shared between instances: with more than one API instance behind
//! a load balancer this store has to be replaced by a shared one.

use std::{collections::HashMap, sync::Mutex};

use chrono::{DateTime, Utc};
use emails_core::{
    models::{MailAccess, MailAccessToken},
    ports::MailAccessStore,
};
use user_id::UserId;

#[cfg(test)]
mod test;

/// [`MailAccessStore`] backed by a map in memory.
#[derive(Default)]
pub struct InMemoryMailAccessStore {
    keys: Mutex<HashMap<UserId, MailAccess>>,
}

impl InMemoryMailAccessStore {
    /// Create an empty store.
    pub fn new() -> Self {
        Self::default()
    }
}

impl MailAccessStore for InMemoryMailAccessStore {
    async fn put(&self, owner: UserId, access: MailAccess, now: DateTime<Utc>) {
        // A poisoned lock means a panic mid-update. Losing the connection is
        // the safe outcome: the person is asked to reconnect.
        let Ok(mut keys) = self.keys.lock() else {
            return;
        };

        // Connecting is the only time the map grows, so it is also when
        // expired keys are swept out.
        keys.retain(|_, held| held.expires_at > now);
        keys.insert(owner, access);
    }

    async fn get(&self, owner: UserId, now: DateTime<Utc>) -> Option<MailAccessToken> {
        let mut keys = self.keys.lock().ok()?;

        if keys.get(&owner)?.expires_at <= now {
            keys.remove(&owner);
            return None;
        }

        keys.get(&owner).map(|access| access.token.clone())
    }

    async fn connected_until(&self, owner: UserId, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let keys = self.keys.lock().ok()?;
        let access = keys.get(&owner)?;

        (access.expires_at > now).then_some(access.expires_at)
    }

    async fn remove(&self, owner: UserId) {
        if let Ok(mut keys) = self.keys.lock() {
            keys.remove(&owner);
        }
    }
}
