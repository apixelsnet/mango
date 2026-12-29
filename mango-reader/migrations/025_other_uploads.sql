-- Another upload of the chapter was here when this one was found, or came along with it: the
-- chapter was news once, and is not again.
ALTER TABLE chapters ADD COLUMN again INTEGER NOT NULL DEFAULT 0;

-- Whether a chapter was read in another of its uploads.
CREATE INDEX chapters_read ON chapters(manga_id, chapter_number) WHERE read = 1;
