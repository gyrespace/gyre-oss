-- The email import becomes a sync that resumes: the newest page first, then
-- older pages one at a time, and new mail through Gmail's change log.
--
-- The new columns hold positions in the person's mailbox, not mail:
--   history_id  Gmail's change-log position after the last check for new
--               mail. Changes after it are fetched as new.
--   page_token  Gmail's opaque cursor for the next, older page of the inbox.
--               Useless without the person's access token, which is never
--               stored.
-- Both survive the access token, so the next sign-in carries on.
ALTER TABLE email_imports
    DROP COLUMN imported_count,
    ADD COLUMN progressed_at timestamptz,
    ADD COLUMN history_id text,
    ADD COLUMN page_token text,
    ADD COLUMN older_mail_complete boolean NOT NULL DEFAULT false,
    ADD COLUMN inbox_total integer CHECK (inbox_total >= 0);

-- Imports recorded before this held only the newest 100 messages and no
-- position. They count as partly done: the next sign-in takes a position
-- and copies the rest, skipping the messages already stored.
UPDATE email_imports
SET progressed_at = COALESCE(finished_at, started_at),
    status = CASE WHEN status = 'access_not_granted' THEN status ELSE 'running' END,
    finished_at = NULL;

ALTER TABLE email_imports
    ALTER COLUMN progressed_at SET NOT NULL;
