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
    report_by INTEGER,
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

-- what comes of a task's own work is told apart from what it is told: only words start a reported task again. The
-- shopper wrote its own notices with "(Not from" before them
CREATE TABLE notices_by_kind (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session TEXT NOT NULL REFERENCES sessions (id),
    text TEXT NOT NULL,
    wakes INTEGER NOT NULL CHECK (wakes IN (0, 1)),
    turn TEXT,
    kept_at INTEGER NOT NULL,
    kind TEXT NOT NULL DEFAULT 'words' CHECK (kind IN ('words', 'progress', 'task_report')),
    task TEXT
);

INSERT INTO notices_by_kind (id, session, text, wakes, turn, kept_at, kind, task)
SELECT
    id, session, text, wakes, turn, kept_at,
    CASE WHEN session LIKE 'task:%' AND text LIKE '(Not from %' THEN 'progress' ELSE kind END,
    task
FROM notices
ORDER BY id;

DROP TABLE notices;
ALTER TABLE notices_by_kind RENAME TO notices;
CREATE INDEX notices_by_session ON notices (session, turn, id);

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

-- the previous release's watches were orders of their own; none was ever kept, as no task could be watching
ALTER TABLE searches DROP COLUMN watch_until;

-- what an answer still has to show after its words: a task's picks and listings, as JSON
ALTER TABLE answers ADD COLUMN showings TEXT NOT NULL DEFAULT '[]';
