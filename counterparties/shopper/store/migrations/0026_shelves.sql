-- what a source lists for a watched search, as its newest roll left it. Its ads, each with when it was listed first and
-- last and since when it is missed or gone, are read by the shelf alone, so they are JSON; times are in milliseconds
CREATE TABLE shelves (
    watch TEXT NOT NULL REFERENCES watch_schedules (id),
    counterparty TEXT NOT NULL,
    task TEXT NOT NULL REFERENCES tasks (id),
    ads TEXT NOT NULL,
    -- when all it lists was seen first
    known_since INTEGER,
    last_roll_at INTEGER NOT NULL,
    is_whole INTEGER NOT NULL CHECK (is_whole IN (0, 1)),
    PRIMARY KEY (watch, counterparty)
);

CREATE INDEX shelves_by_task ON shelves (task);

-- up to when a watching task's person was told how its market does
ALTER TABLE tasks ADD COLUMN market_told_at INTEGER;
