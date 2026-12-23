-- A name the person chose for themselves. `users.name` stays Google's and
-- is still refreshed at every sign-in; when this is set, the app shows it
-- instead, so a sign-in never undoes an edit.
ALTER TABLE users
    ADD COLUMN display_name text
        CHECK (char_length(display_name) BETWEEN 1 AND 100);
