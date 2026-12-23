#![deny(missing_docs)]
//! The id of a signed-in user, shared by every domain that owns per-user data.

use uuid::Uuid;

/// Identifies one user account.
///
/// The auth middleware puts the signed-in user's id into the request
/// extensions; handlers behind it read it from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UserId(pub Uuid);
