//! Keeps each connected mailbox importing in the background.
//!
//! After sign-in, one task per person copies older mail page by page until
//! all of it is stored. While the person has the inbox open, the same task
//! also checks Gmail for new mail every [`NEW_MAIL_INTERVAL`]. The task
//! ends when the mailbox key expires or is revoked, or when older mail is
//! all copied and nobody has looked at the inbox for [`VIEWER_TIMEOUT`].
//! Looking at the inbox again starts a new one.
//!
//! Nothing here decides what to import: every step is a call on the
//! [`EmailService`], which reads and saves its own position. This module
//! only decides when.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use emails_core::{
    models::{Backfill, EmailError, NewMail},
    ports::EmailService,
};
use tokio::time::Instant;
use user_id::UserId;

#[cfg(test)]
mod test;

/// How often an open inbox checks for new mail. With the page asking for
/// the inbox every few seconds, new mail shows within seconds of arriving.
pub const NEW_MAIL_INTERVAL: Duration = Duration::from_secs(5);

/// How long after the inbox was last asked for the person counts as still
/// looking at it.
pub const VIEWER_TIMEOUT: Duration = Duration::from_secs(30);

/// Failed steps in a row after which the import is recorded as failed and
/// the task stops. The next sign-in resumes it.
pub const MAX_FAILURES_IN_A_ROW: u32 = 5;

/// The pause after the first failed step; it doubles after each one more.
pub const FIRST_FAILURE_PAUSE: Duration = Duration::from_secs(2);

/// The pause after Gmail says the person's quota is used up. Gmail counts
/// per minute, so a minute always clears it. A rate limit is not a
/// failure: the import waits and carries on.
pub const RATE_LIMIT_PAUSE: Duration = Duration::from_secs(60);

/// Starts and keeps track of the background import of each mailbox.
pub struct MailSync<S> {
    inner: Arc<Inner<S>>,
}

impl<S> Clone for MailSync<S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

struct Inner<S> {
    service: Arc<S>,
    owners: Mutex<HashMap<UserId, Activity>>,
}

/// What is known about one person's mailbox right now.
#[derive(Default)]
struct Activity {
    /// Whether a task is importing for them.
    syncing: bool,
    /// When they last asked for their inbox.
    viewed_at: Option<Instant>,
}

impl<S: EmailService> MailSync<S> {
    /// Drive the imports of `service`.
    pub fn new(service: Arc<S>) -> Self {
        Self {
            inner: Arc::new(Inner {
                service,
                owners: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// The owner just connected their mailbox: start importing, unless an
    /// import is already running for them.
    pub fn start(&self, owner: UserId) {
        self.ensure_running(owner, false);
    }

    /// The owner asked for their inbox: check for new mail while they look,
    /// and start an import if none is running.
    pub fn viewed(&self, owner: UserId) {
        self.ensure_running(owner, true);
    }

    /// Whether an import task is running for the owner.
    pub fn is_syncing(&self, owner: UserId) -> bool {
        self.inner
            .owners()
            .get(&owner)
            .is_some_and(|activity| activity.syncing)
    }

    fn ensure_running(&self, owner: UserId, viewed: bool) {
        {
            let mut owners = self.inner.owners();
            let activity = owners.entry(owner).or_default();

            if viewed {
                activity.viewed_at = Some(Instant::now());
            }

            if activity.syncing {
                return;
            }

            activity.syncing = true;
        }

        let inner = Arc::clone(&self.inner);

        tokio::spawn(async move {
            // Marks the task finished however it ends, a panic included.
            let _finished = Finished {
                inner: Arc::clone(&inner),
                owner,
            };

            inner.run(owner).await;
        });
    }
}

impl<S> Inner<S> {
    /// The table of owners. A panic elsewhere while it was held does not
    /// leave it unusable: its entries are plain flags and times.
    fn owners(&self) -> MutexGuard<'_, HashMap<UserId, Activity>> {
        self.owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn viewed_recently(&self, owner: UserId) -> bool {
        self.owners()
            .get(&owner)
            .and_then(|activity| activity.viewed_at)
            .is_some_and(|viewed_at| viewed_at.elapsed() < VIEWER_TIMEOUT)
    }
}

impl<S: EmailService> Inner<S> {
    /// Import for `owner` until there is nothing left to do or nobody to do
    /// it for.
    async fn run(&self, owner: UserId) {
        let mut last_check: Option<Instant> = None;
        let mut older_mail_done = false;
        let mut failures = 0;

        loop {
            // New mail: once at the start, then on schedule while the person
            // is looking.
            let check_due = last_check.is_none_or(|at| at.elapsed() >= NEW_MAIL_INTERVAL);

            if check_due && (last_check.is_none() || self.viewed_recently(owner)) {
                last_check = Some(Instant::now());

                match self.service.import_new_mail(owner).await {
                    Ok(NewMail::Checked) => failures = 0,
                    Ok(NewMail::Disconnected) => return,
                    Err(error) => {
                        if self.give_up(owner, &mut failures, &error).await {
                            return;
                        }
                    }
                }
            }

            // Older mail: one page per turn of the loop, so new mail is
            // checked between pages.
            if !older_mail_done {
                match self.service.import_older_mail(owner).await {
                    Ok(Backfill::More) => {
                        failures = 0;
                        continue;
                    }
                    Ok(Backfill::Done) => {
                        failures = 0;
                        older_mail_done = true;
                    }
                    Ok(Backfill::Disconnected) => return,
                    Err(error) => {
                        if self.give_up(owner, &mut failures, &error).await {
                            return;
                        }
                        continue;
                    }
                }
            }

            // Only new mail is left, and only someone looking needs it.
            if !self.viewed_recently(owner) {
                return;
            }

            let next_check = last_check.map_or_else(Instant::now, |at| at + NEW_MAIL_INTERVAL);
            tokio::time::sleep_until(next_check).await;
        }
    }

    /// Pause after a failed step. Returns whether to stop: after too many
    /// failures in a row the import is recorded as failed. A rate limit is
    /// waited out and never counts as a failure.
    async fn give_up(&self, owner: UserId, failures: &mut u32, error: &EmailError) -> bool {
        if matches!(error, EmailError::RateLimited) {
            tracing::info!(pause = ?RATE_LIMIT_PAUSE, "Gmail's per-minute limit was reached; waiting");
            tokio::time::sleep(RATE_LIMIT_PAUSE).await;
            return false;
        }

        *failures += 1;
        tracing::warn!(?error, failures = *failures, "an import step failed");

        if *failures >= MAX_FAILURES_IN_A_ROW {
            if let Err(error) = self.service.record_import_failed(owner).await {
                tracing::error!(?error, "could not record a failed import");
            }
            return true;
        }

        tokio::time::sleep(FIRST_FAILURE_PAUSE * 2_u32.pow(*failures - 1)).await;
        false
    }
}

/// Marks an owner's task as finished when dropped.
struct Finished<S> {
    inner: Arc<Inner<S>>,
    owner: UserId,
}

impl<S> Drop for Finished<S> {
    fn drop(&mut self) {
        let mut owners = self.inner.owners();

        let forget = owners.get_mut(&self.owner).is_some_and(|activity| {
            activity.syncing = false;
            activity
                .viewed_at
                .is_none_or(|viewed_at| viewed_at.elapsed() >= VIEWER_TIMEOUT)
        });

        // Nobody is looking: drop the entry, so the table holds only people
        // who are active.
        if forget {
            owners.remove(&self.owner);
        }
    }
}
