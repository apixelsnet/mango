-- What kind of failure it was, since when, and when it is tried again.

-- `kind` is one of those in problems.rs. `since` stays while failures follow each other;
-- `tries` counts them. `retry_at`: asked again then, before the next run; null: with that run.
ALTER TABLE update_errors ADD COLUMN kind TEXT NOT NULL DEFAULT 'error';
ALTER TABLE update_errors ADD COLUMN since INTEGER NOT NULL DEFAULT 0;
ALTER TABLE update_errors ADD COLUMN tries INTEGER NOT NULL DEFAULT 1;
ALTER TABLE update_errors ADD COLUMN retry_at INTEGER;
UPDATE update_errors SET since = at, kind = CASE WHEN error LIKE 'Not checked%' THEN 'unchecked' ELSE 'error' END;

-- `revived` counts how often a chapter given up on was queued again because its source answered.
ALTER TABLE downloads ADD COLUMN kind TEXT;
ALTER TABLE downloads ADD COLUMN revived INTEGER NOT NULL DEFAULT 0;

-- The problems the owner was told of. A row goes when its problem does, so it can be told of again.
CREATE TABLE alerts (
    name TEXT PRIMARY KEY,
    at   INTEGER NOT NULL
) WITHOUT ROWID;
