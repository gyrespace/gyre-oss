-- Labels the person made in Gmail, listed read-only in the folder menu.
-- Emails carry a label's id (`Label_` and digits) in `emails.labels`; its
-- name is kept here, encrypted like other email content, since a label's
-- name can say as much as a subject.
CREATE TABLE email_labels (
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    label_id text NOT NULL CHECK (label_id ~ '^Label_[0-9]+$'),
    name_enc bytea NOT NULL CHECK (octet_length(name_enc) >= 33),
    PRIMARY KEY (owner_id, label_id)
);

-- Which rules filled in a row's `labels`: 1 kept system labels only, 2 also
-- the ids of labels the person made. Rows at 1 are read again by the next
-- copy of the mailbox; until then their folders work as before.
ALTER TABLE emails
    ADD COLUMN labels_version smallint NOT NULL DEFAULT 1;

UPDATE email_imports
SET history_id = NULL,
    page_token = NULL,
    older_mail_complete = false,
    finished_at = NULL,
    status = CASE WHEN status = 'completed' THEN 'running' ELSE status END;
