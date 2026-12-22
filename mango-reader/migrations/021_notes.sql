-- The reader's own note on a title and rating of it, from 1 to 10. They are never sent anywhere.
ALTER TABLE manga ADD COLUMN note TEXT;
ALTER TABLE manga ADD COLUMN rating INTEGER;
