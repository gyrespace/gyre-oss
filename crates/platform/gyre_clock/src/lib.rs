#![deny(missing_docs)]
//! The current time as a port, so services that reason about time (session
//! expiry, stale imports) can be tested with a clock the test moves.

use chrono::{DateTime, Utc};

/// Where a service reads the current time.
pub trait Clock: Send + Sync + 'static {
    /// The current time.
    fn now(&self) -> DateTime<Utc>;
}

/// The real clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
