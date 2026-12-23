-- Emails copied from a person's mail provider for the home page. Only list
-- fields are kept: never bodies or attachments.
CREATE TABLE emails (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- The provider's ids for the message and its conversation.
    provider_id text NOT NULL,
    thread_id text NOT NULL,
    -- From the From header. The name is empty when the header has only an
    -- address.
    sender_name text NOT NULL,
    sender_address text NOT NULL,
    subject text NOT NULL,
    snippet text NOT NULL,
    received_at timestamptz NOT NULL,
    unread boolean NOT NULL,
    UNIQUE (owner_id, provider_id)
);

-- The home page reads one owner's newest emails first.
CREATE INDEX emails_owner_received_at_idx ON emails (owner_id, received_at DESC, id DESC);

-- The latest import per person: one row, replaced when a new run starts.
CREATE TABLE email_imports (
    owner_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    status text NOT NULL
        CHECK (status IN ('running', 'completed', 'failed', 'access_not_granted')),
    -- When the run started; also identifies the run when it reports back.
    started_at timestamptz NOT NULL,
    finished_at timestamptz,
    imported_count integer NOT NULL DEFAULT 0 CHECK (imported_count >= 0)
);
