-- An API token that only reads: the library, chapters and pages, history and updates.
ALTER TABLE app_passwords ADD COLUMN read_only INTEGER NOT NULL DEFAULT 0;
