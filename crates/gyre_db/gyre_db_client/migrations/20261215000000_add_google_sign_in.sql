-- Accounts. A person is identified by Google's stable subject id; the email
-- and name are refreshed from Google at every sign-in.
CREATE TABLE users (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    google_subject text NOT NULL UNIQUE,
    email text NOT NULL,
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Sessions. Only the SHA-256 of the cookie's token is stored, so reading
-- this table yields nothing a browser could present.
CREATE TABLE sessions (
    token_hash bytea PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

CREATE INDEX sessions_user_id_idx ON sessions (user_id);
CREATE INDEX sessions_expires_at_idx ON sessions (expires_at);

-- Notes now belong to a user. Notes written before sign-in existed keep a
-- NULL owner: they are not deleted, and no one can list or delete them
-- through the API.
ALTER TABLE notes
    ADD COLUMN owner_id uuid REFERENCES users (id) ON DELETE CASCADE;

-- The list endpoint reads one owner's newest notes first.
DROP INDEX notes_created_at_idx;
CREATE INDEX notes_owner_created_at_idx ON notes (owner_id, created_at DESC, id DESC);
