-- no-transaction
-- a message that showed a task's listings, and watching fields on tasks and searches
PRAGMA foreign_keys = OFF;
BEGIN;

CREATE TABLE showings_any (
    kept INTEGER PRIMARY KEY,
    bot INTEGER NOT NULL,
    person INTEGER NOT NULL,
    message INTEGER NOT NULL,
    errand TEXT NOT NULL,
    candidates TEXT NOT NULL,
    UNIQUE (bot, person, message)
);
INSERT INTO showings_any (bot, person, message, errand, candidates)
SELECT bot, person, message, errand, candidates FROM showings ORDER BY kept;
DROP TABLE showings;
ALTER TABLE showings_any RENAME TO showings;
CREATE INDEX showings_by_person ON showings (person, kept);

COMMIT;

PRAGMA foreign_keys = ON;

ALTER TABLE tasks ADD COLUMN watch_until INTEGER;
ALTER TABLE tasks ADD COLUMN watch_wakes_at INTEGER;
ALTER TABLE tasks ADD COLUMN watch_from INTEGER NOT NULL DEFAULT 0;
ALTER TABLE searches ADD COLUMN watch_until INTEGER;
