-- no-transaction
-- watches become scheduled listing searches; tasks may be watched while still working
PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE tasks_watched (
    id TEXT PRIMARY KEY,
    person INTEGER NOT NULL,
    title TEXT NOT NULL,
    brief TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('working', 'waiting', 'reported', 'watching', 'stopped', 'failed')),
    plan TEXT NOT NULL,
    asked_bot INTEGER NOT NULL,
    asked_person INTEGER NOT NULL,
    asked_number INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    watch_until INTEGER,
    watch_wakes_at INTEGER,
    watch_from INTEGER NOT NULL DEFAULT 0,
    watch_cadence TEXT CHECK (watch_cadence IN ('hourly', 'every_6_hours', 'every_12_hours', 'daily')),
    version INTEGER NOT NULL
);

INSERT INTO tasks_watched (
    id, person, title, brief, state, plan, asked_bot, asked_person, asked_number, tries,
    watch_until, watch_wakes_at, watch_from, watch_cadence, version
)
SELECT
    id, person, title, brief, state, plan, asked_bot, asked_person, asked_number, tries,
    watch_until, watch_wakes_at, watch_from, NULL, version
FROM tasks
ORDER BY id;

DROP TABLE tasks;
ALTER TABLE tasks_watched RENAME TO tasks;
CREATE INDEX tasks_by_person ON tasks (person);

-- one listing search of a watched task, published at the broker as a schedule
CREATE TABLE watch_schedules (
    id TEXT PRIMARY KEY,
    task TEXT NOT NULL REFERENCES tasks (id),
    name TEXT NOT NULL,
    terms TEXT NOT NULL,
    cadence TEXT NOT NULL CHECK (cadence IN ('hourly', 'every_6_hours', 'every_12_hours', 'daily')),
    state TEXT NOT NULL CHECK (state IN ('pending', 'running', 'ending', 'ended')),
    current_order TEXT,
    last_error TEXT,
    version INTEGER NOT NULL
);

CREATE INDEX watch_schedules_by_task ON watch_schedules (task, id);

COMMIT;

PRAGMA foreign_keys = ON;

ALTER TABLE searches ADD COLUMN schedule_id TEXT REFERENCES watch_schedules (id);
CREATE INDEX searches_by_schedule ON searches (schedule_id);
