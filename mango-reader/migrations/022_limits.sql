-- What an admin keeps from an account. A title from a source past the account's limits is
-- barred: 1, or 2 when it was in the library, where it goes back once the limits allow it.

ALTER TABLE manga ADD COLUMN barred INTEGER NOT NULL DEFAULT 0;

-- Whatever adds titles to the library or chapters to the queue passes over barred ones.
CREATE TRIGGER manga_barred BEFORE UPDATE OF in_library ON manga
WHEN NEW.in_library = 1 AND NEW.barred <> 0
BEGIN
    SELECT RAISE(IGNORE);
END;

CREATE TRIGGER downloads_barred BEFORE INSERT ON downloads
WHEN (SELECT m.barred FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE c.id = NEW.chapter_id) <> 0
BEGIN
    SELECT RAISE(IGNORE);
END;
