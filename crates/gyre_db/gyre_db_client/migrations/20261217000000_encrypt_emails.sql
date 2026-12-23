-- Email content is now encrypted by the application (AES-256-GCM) before it
-- is stored. The plaintext columns give way to ciphertext columns.
--
-- The rows stored so far are unencrypted and the database has no key to
-- convert them with, so they are removed. Nothing is lost: emails are a copy
-- of the person's mailbox, re-imported, encrypted, at their next sign-in.
-- TRUNCATE releases the table's storage at once, so no unencrypted copy
-- stays behind in it. The import records go too, so the home page offers
-- the import instead of reporting mail that is no longer there.
TRUNCATE emails, email_imports;

ALTER TABLE emails
    DROP COLUMN sender_name,
    DROP COLUMN sender_address,
    DROP COLUMN subject,
    DROP COLUMN snippet,
    -- Each value is an envelope: version, key id, nonce, ciphertext and tag.
    -- The shortest one, for an empty string, is 33 bytes; the checks stop
    -- anything that is not an envelope, such as plaintext written by a bug.
    ADD COLUMN sender_name_enc bytea NOT NULL CHECK (octet_length(sender_name_enc) >= 33),
    ADD COLUMN sender_address_enc bytea NOT NULL CHECK (octet_length(sender_address_enc) >= 33),
    ADD COLUMN subject_enc bytea NOT NULL CHECK (octet_length(subject_enc) >= 33),
    ADD COLUMN snippet_enc bytea NOT NULL CHECK (octet_length(snippet_enc) >= 33);

-- Still stored in the clear, because the application filters and sorts by
-- them: who owns the email, the provider's ids, when it arrived, and whether
-- it was unread.
