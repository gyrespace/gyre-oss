-- Profile pictures. Each is a small PNG the API re-encoded itself from what
-- the person uploaded, so nothing the upload carried (metadata such as a
-- photo's location, or anything hidden in the file) is kept. One per
-- person; it goes with the account.
CREATE TABLE user_avatars (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    image bytea NOT NULL CHECK (octet_length(image) BETWEEN 1 AND 524288),
    updated_at timestamptz NOT NULL
);
