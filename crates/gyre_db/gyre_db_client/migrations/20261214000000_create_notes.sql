CREATE TABLE notes (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    title text NOT NULL,
    body text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- The list endpoint reads the newest notes first.
CREATE INDEX notes_created_at_idx ON notes (created_at DESC, id DESC);
