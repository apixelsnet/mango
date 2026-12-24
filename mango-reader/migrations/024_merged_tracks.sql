-- Tracker links belong to the title that is followed. Those of a title merged into another
-- stayed on it, where nothing looks: they move to the title it is merged into. One the other
-- title has a link of its own for stays where it is.
INSERT OR IGNORE INTO tracks (manga_id, tracker, library_id, media_id, url, title, last_chapter_read, total_chapters, score, status, started_at, finished_at)
SELECT m.merged_into, t.tracker, t.library_id, t.media_id, t.url, t.title, t.last_chapter_read, t.total_chapters, t.score, t.status, t.started_at, t.finished_at
FROM tracks t JOIN manga m ON m.id = t.manga_id
WHERE m.merged_into IS NOT NULL
ORDER BY m.merged_at, m.id;

DELETE FROM tracks WHERE EXISTS (
    SELECT 1 FROM manga m JOIN tracks own ON own.manga_id = m.merged_into
    WHERE m.id = tracks.manga_id AND own.tracker = tracks.tracker AND own.media_id = tracks.media_id AND own.library_id = tracks.library_id
);
