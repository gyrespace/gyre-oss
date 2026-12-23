-- Opening a conversation reads one person's messages in one thread, oldest
-- first, and the inbox joins its chosen threads back to their messages.
-- Without this both read every message the person has; with it they read
-- only the thread's.
CREATE INDEX emails_owner_thread_idx ON emails (owner_id, thread_id, received_at, id);
