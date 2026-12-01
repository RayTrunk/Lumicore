-- Seiten pro Display: jedes Widget liegt auf genau einer Seite, die erste ist 0.
ALTER TABLE widgets ADD COLUMN page INTEGER NOT NULL DEFAULT 0;
