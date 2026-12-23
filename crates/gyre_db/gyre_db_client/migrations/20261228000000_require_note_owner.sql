-- Every note belongs to someone. Notes written before sign-in existed were
-- left without an owner (20261215000000_add_google_sign_in.sql); no one
-- could list or delete them, and none has been written since. They are
-- deleted, and the database now refuses a note without an owner.

DELETE FROM notes WHERE owner_id IS NULL;

ALTER TABLE notes ALTER COLUMN owner_id SET NOT NULL;
