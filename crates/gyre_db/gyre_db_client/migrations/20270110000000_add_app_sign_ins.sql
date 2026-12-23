-- Sign-ins the system browser finished for the desktop app, waiting for the
-- app to redeem the one-time code it was handed. Only the SHA-256 of the
-- code is stored, so reading this table yields nothing the app could
-- present; the challenge is the S256 of a verifier only the app holds. A
-- code is deleted the first time it is presented, and two minutes is all it
-- lives.
CREATE TABLE app_sign_ins (
    code_hash bytea PRIMARY KEY CHECK (octet_length(code_hash) = 32),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    challenge text NOT NULL CHECK (challenge ~ '^[A-Za-z0-9_-]{43}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

CREATE INDEX app_sign_ins_user_id_idx ON app_sign_ins (user_id);
CREATE INDEX app_sign_ins_expires_at_idx ON app_sign_ins (expires_at);
