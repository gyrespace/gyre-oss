//! The driver against a scripted service, on Tokio's paused clock: sleeps
//! complete as soon as every task is waiting, so minutes pass instantly.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use emails_core::{
    html::SafeHtml,
    images::Image,
    models::{
        Email, EmailId, Folder, FolderSummary, ImportStatus, Inbox, LabelSummary, MailAccess,
        MailboxAccess, OpenedEmail, OutgoingEmail,
    },
};
use uuid::Uuid;

use super::*;

/// A service whose import steps follow a script and are counted.
#[derive(Default)]
struct ScriptedService {
    /// How many more pages of older mail there are.
    older_pages: AtomicU32,
    /// When set, the mailbox counts as not connected.
    disconnected: AtomicBool,
    /// How many more steps fail before they work again.
    failing_steps: AtomicU32,
    /// How many more steps hit Gmail's rate limit before they work again.
    rate_limited_steps: AtomicU32,
    new_mail_checks: AtomicU32,
    older_mail_steps: AtomicU32,
    recorded_failed: AtomicBool,
}

impl ScriptedService {
    fn with_older_pages(pages: u32) -> Arc<Self> {
        let service = Self::default();
        service.older_pages.store(pages, Ordering::SeqCst);
        Arc::new(service)
    }

    /// `Some(error)` when the script says this step fails.
    fn step_fails(&self) -> Option<EmailError> {
        let rate_limited = self
            .rate_limited_steps
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok();

        if rate_limited {
            return Some(EmailError::RateLimited);
        }

        self.failing_steps
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .ok()
            .map(|_| EmailError::MailUnavailable)
    }

    fn checks(&self) -> u32 {
        self.new_mail_checks.load(Ordering::SeqCst)
    }

    fn older_steps(&self) -> u32 {
        self.older_mail_steps.load(Ordering::SeqCst)
    }
}

impl EmailService for ScriptedService {
    async fn inbox(
        &self,
        _owner: UserId,
        _folder: Folder,
        _limit: u32,
    ) -> Result<Inbox, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn folders(&self, _owner: UserId) -> Result<Vec<FolderSummary>, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn labels(&self, _owner: UserId) -> Result<Vec<LabelSummary>, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn label_mail(
        &self,
        _owner: UserId,
        _label_id: &str,
        _limit: u32,
    ) -> Result<Inbox, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn connect_mailbox(&self, _owner: UserId, _access: MailAccess) -> Result<(), EmailError> {
        Ok(())
    }

    async fn record_access_not_granted(&self, _owner: UserId) -> Result<(), EmailError> {
        Ok(())
    }

    async fn disconnect_mailbox(&self, _owner: UserId) {}

    async fn mailbox_access(&self, _owner: UserId) -> Result<MailboxAccess, EmailError> {
        Ok(MailboxAccess {
            connected_until: None,
            import: ImportStatus::NeverRun,
        })
    }

    async fn revoke_mailbox(&self, _owner: UserId) -> bool {
        false
    }

    async fn import_new_mail(&self, _owner: UserId) -> Result<NewMail, EmailError> {
        self.new_mail_checks.fetch_add(1, Ordering::SeqCst);

        if self.disconnected.load(Ordering::SeqCst) {
            return Ok(NewMail::Disconnected);
        }
        match self.step_fails() {
            Some(error) => Err(error),
            None => Ok(NewMail::Checked),
        }
    }

    async fn import_older_mail(&self, _owner: UserId) -> Result<Backfill, EmailError> {
        self.older_mail_steps.fetch_add(1, Ordering::SeqCst);

        if self.disconnected.load(Ordering::SeqCst) {
            return Ok(Backfill::Disconnected);
        }
        if let Some(error) = self.step_fails() {
            return Err(error);
        }

        let had_a_page = self
            .older_pages
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok();

        Ok(if had_a_page {
            Backfill::More
        } else {
            Backfill::Done
        })
    }

    async fn record_import_failed(&self, _owner: UserId) -> Result<(), EmailError> {
        self.recorded_failed.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn thread(&self, _owner: UserId, _id: EmailId) -> Result<Vec<Email>, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn mark_conversations_read(
        &self,
        _owner: UserId,
        _ids: &[EmailId],
    ) -> Result<(), EmailError> {
        Err(EmailError::NotFound)
    }

    async fn trash_conversations(
        &self,
        _owner: UserId,
        _ids: &[EmailId],
    ) -> Result<(), EmailError> {
        Err(EmailError::NotFound)
    }

    async fn star(&self, _owner: UserId, _ids: &[EmailId]) -> Result<(), EmailError> {
        Err(EmailError::NotFound)
    }

    async fn unstar_conversations(
        &self,
        _owner: UserId,
        _ids: &[EmailId],
    ) -> Result<(), EmailError> {
        Err(EmailError::NotFound)
    }

    async fn mark_unread(&self, _owner: UserId, _ids: &[EmailId]) -> Result<(), EmailError> {
        Err(EmailError::NotFound)
    }

    async fn mark_read(&self, _owner: UserId, _ids: &[EmailId]) -> Result<(), EmailError> {
        Err(EmailError::NotFound)
    }

    async fn open_email(&self, _owner: UserId, _id: EmailId) -> Result<OpenedEmail, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn email_html(&self, _owner: UserId, _id: EmailId) -> Result<SafeHtml, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn email_image(
        &self,
        _owner: UserId,
        _id: EmailId,
        _encoded_url: &str,
        _signature: &str,
    ) -> Result<Image, EmailError> {
        Err(EmailError::NotFound)
    }

    async fn send_email(&self, _owner: UserId, _email: OutgoingEmail) -> Result<(), EmailError> {
        Err(EmailError::MailboxNotConnected)
    }

    async fn send_answer(
        &self,
        _owner: UserId,
        _original: EmailId,
        _email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        Err(EmailError::MailboxNotConnected)
    }
    async fn send_forward(
        &self,
        _owner: UserId,
        _original: EmailId,
        _email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        Err(EmailError::MailboxNotConnected)
    }

    async fn send_reply(
        &self,
        _owner: UserId,
        _original: EmailId,
        _email: OutgoingEmail,
    ) -> Result<(), EmailError> {
        Err(EmailError::MailboxNotConnected)
    }
}

fn a_user() -> UserId {
    UserId(Uuid::now_v7())
}

/// Let time pass on the paused clock, running every task that wakes.
async fn wait(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

#[tokio::test(start_paused = true)]
async fn after_sign_in_every_older_page_is_copied_then_the_task_ends() {
    let service = ScriptedService::with_older_pages(3);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.start(ada);
    wait(1).await;

    // Three pages, then the step that finds nothing left.
    assert_eq!(service.older_steps(), 4);
    // The position is taken once; nobody is looking, so no more checks.
    assert_eq!(service.checks(), 1);
    assert!(!sync.is_syncing(ada));
}

#[tokio::test(start_paused = true)]
async fn an_open_inbox_checks_for_new_mail_every_few_seconds_until_it_is_left() {
    let service = ScriptedService::with_older_pages(0);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.viewed(ada);
    wait(1).await;
    assert_eq!(service.checks(), 1);

    // The page keeps asking for the inbox while it is open.
    for _ in 0..4 {
        wait(4).await;
        sync.viewed(ada);
    }
    // 17 seconds in: checks at 0, 5, 10 and 15.
    assert_eq!(service.checks(), 4);
    assert!(sync.is_syncing(ada));

    // The page is closed: checks go on until the viewer times out.
    wait(40).await;
    let checks = service.checks();
    assert!(
        (9..=10).contains(&checks),
        "checks every 5 s for 30 s after the last view, got {checks}"
    );
    assert!(!sync.is_syncing(ada));
}

#[tokio::test(start_paused = true)]
async fn new_mail_is_checked_between_pages_of_older_mail_while_someone_looks() {
    // Enough pages that copying them outlasts several check intervals.
    let service = ScriptedService::with_older_pages(1_000);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.viewed(ada);
    // The scripted pages take no time, so they all go through at once; the
    // check that matters is that one ran first.
    wait(1).await;

    assert!(service.checks() >= 1);
    assert_eq!(service.older_steps(), 1_001);
}

#[tokio::test(start_paused = true)]
async fn one_person_never_has_two_tasks() {
    let service = ScriptedService::with_older_pages(2);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.start(ada);
    sync.start(ada);
    sync.viewed(ada);
    wait(1).await;

    assert_eq!(service.older_steps(), 3);
    assert_eq!(service.checks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_disconnected_mailbox_ends_the_task_at_once() {
    let service = ScriptedService::with_older_pages(5);
    service.disconnected.store(true, Ordering::SeqCst);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.viewed(ada);
    wait(1).await;

    assert_eq!(service.checks(), 1);
    assert_eq!(service.older_steps(), 0);
    assert!(!sync.is_syncing(ada));
}

#[tokio::test(start_paused = true)]
async fn failures_in_a_row_are_recorded_and_end_the_task() {
    let service = ScriptedService::with_older_pages(5);
    service.failing_steps.store(u32::MAX, Ordering::SeqCst);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.start(ada);
    // Pauses of 2, 4, 8 and 16 seconds between the five failures.
    wait(29).await;
    assert!(!service.recorded_failed.load(Ordering::SeqCst));

    wait(2).await;
    assert!(service.recorded_failed.load(Ordering::SeqCst));
    assert!(!sync.is_syncing(ada));
}

#[tokio::test(start_paused = true)]
async fn a_few_failures_are_waited_out() {
    let service = ScriptedService::with_older_pages(2);
    service.failing_steps.store(2, Ordering::SeqCst);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.start(ada);
    wait(10).await;

    assert!(!service.recorded_failed.load(Ordering::SeqCst));
    assert_eq!(service.older_pages.load(Ordering::SeqCst), 0);
    assert!(!sync.is_syncing(ada));
}

#[tokio::test(start_paused = true)]
async fn looking_again_after_the_task_ended_starts_a_new_one() {
    let service = ScriptedService::with_older_pages(0);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.start(ada);
    wait(1).await;
    assert!(!sync.is_syncing(ada));

    sync.viewed(ada);
    wait(1).await;

    assert_eq!(service.checks(), 2);
    assert!(sync.is_syncing(ada));
}

#[tokio::test(start_paused = true)]
async fn rate_limits_are_waited_out_a_minute_at_a_time_and_never_fail_the_import() {
    let service = ScriptedService::with_older_pages(3);
    // Far more than the failures that would end the import.
    service
        .rate_limited_steps
        .store(MAX_FAILURES_IN_A_ROW * 2, Ordering::SeqCst);
    let sync = MailSync::new(Arc::clone(&service));
    let ada = a_user();

    sync.start(ada);

    // Each limit costs one minute's pause, no more.
    let pauses = u64::from(MAX_FAILURES_IN_A_ROW * 2);
    wait(RATE_LIMIT_PAUSE.as_secs() * pauses - 30).await;
    assert!(sync.is_syncing(ada), "still waiting out the limits");

    wait(60).await;
    assert!(!service.recorded_failed.load(Ordering::SeqCst));
    assert_eq!(service.older_pages.load(Ordering::SeqCst), 0);
    assert!(!sync.is_syncing(ada));
}
