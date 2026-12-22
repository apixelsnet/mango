-- Chapters missing from a title's list that the reader says are not missing: the numbers
-- `first` to `last`, whole ones. A source may skip a number, or count some twice.
CREATE TABLE gaps_hidden (
    manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    first    INTEGER NOT NULL,
    last     INTEGER NOT NULL,
    PRIMARY KEY (manga_id, first, last)
) WITHOUT ROWID;

-- When the reader put away the note of chapters the source removed, in epoch seconds.
ALTER TABLE manga ADD COLUMN removed_seen INTEGER NOT NULL DEFAULT 0;
