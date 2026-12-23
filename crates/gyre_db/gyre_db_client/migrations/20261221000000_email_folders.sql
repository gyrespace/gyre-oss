-- The import copies the whole mailbox, not just the inbox, so the app can
-- show every Gmail folder. Each email keeps the folders it is in as Gmail's
-- system label ids (INBOX, SENT, DRAFT, SPAM, TRASH, STARRED, IMPORTANT,
-- UNREAD and the CATEGORY_* tabs); a folder is a filter on them. Labels the
-- person made themselves are not kept.
--
-- `labels` is NULL for rows copied before folders existed. Those were all
-- inbox messages, so the inbox still shows them; the next copy of the
-- mailbox fills in their labels.
ALTER TABLE emails
    ADD COLUMN labels text[],
    -- Who a message was sent to, for Sent and Drafts, which list
    -- recipients rather than the sender. Encrypted like the other content
    -- columns; NULL for rows copied before it existed.
    ADD COLUMN recipients_enc bytea
        CHECK (recipients_enc IS NULL OR octet_length(recipients_enc) >= 33);

-- Copy the mailbox afresh: a new position, then every page from the newest.
-- Messages already stored are refreshed rather than copied twice.
UPDATE email_imports
SET history_id = NULL,
    page_token = NULL,
    older_mail_complete = false,
    finished_at = NULL,
    inbox_total = NULL,
    status = CASE WHEN status = 'completed' THEN 'running' ELSE status END;
