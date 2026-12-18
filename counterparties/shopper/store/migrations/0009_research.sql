-- no-transaction
-- an errand whose person said what matters and named no thing first finds out what to look for, in rounds: its stage
-- may be researching or looking up, with the round it is in, and what its research read and came to is JSON. A step may
-- be a round of research. SQLite changes a check only by building its table anew, and the errands' candidates, steps,
-- showings and live messages refer to them, so the keys aren't checked while both are built anew
PRAGMA foreign_keys = OFF;

BEGIN;

-- what each person is after, in the order they started it, and how far it is; times are in milliseconds
CREATE TABLE errands_researched (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    person INTEGER NOT NULL,
    -- the goal, the research, the searches, and what the stage goes on with are read by the errand alone, so they are
    -- JSON
    goal TEXT NOT NULL,
    research TEXT,
    searches TEXT NOT NULL,
    stage TEXT NOT NULL CHECK (
        stage IN (
            'researching', 'looking_up', 'searching', 'sifting', 'comparing', 'answering', 'answered', 'stopped'
        )
    ),
    research_round INTEGER,
    shortlist TEXT,
    ending TEXT,
    round TEXT,
    watch TEXT,
    watching INTEGER NOT NULL DEFAULT 0 CHECK (watching IN (0, 1)),
    wakes_at INTEGER,
    started_at INTEGER NOT NULL,
    version INTEGER NOT NULL,
    CHECK ((stage IN ('researching', 'looking_up')) = (research_round IS NOT NULL))
);

INSERT INTO errands_researched (
    number, id, person, goal, searches, stage, shortlist, ending, round, watch, watching, wakes_at, started_at, version
)
SELECT number, id, person, goal, searches, stage, shortlist, ending, round, watch, watching, wakes_at, started_at, version
FROM errands;

DROP TABLE errands;
ALTER TABLE errands_researched RENAME TO errands;
CREATE INDEX errands_by_person ON errands (person, number);
CREATE INDEX errands_waking ON errands (wakes_at) WHERE wakes_at IS NOT NULL;

-- what errands need done outside themselves: what is underway, since when, and what failed and why
CREATE TABLE steps_researched (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    errand TEXT NOT NULL REFERENCES errands (id),
    person INTEGER NOT NULL,
    work TEXT NOT NULL CHECK (work IN ('ask', 'cancel', 'research', 'sift', 'compare', 'answer')),
    -- an ask and a cancel are for an order, the others for a round of a revision of the goal: a round of choosing is 0
    -- for the first since the goal last changed
    order_id TEXT,
    revision INTEGER,
    round INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL CHECK (state IN ('due', 'underway', 'done', 'failed')),
    tries INTEGER NOT NULL,
    -- for a step underway, when it was claimed
    due_at INTEGER NOT NULL,
    trouble TEXT,
    version INTEGER NOT NULL,
    CHECK ((work IN ('ask', 'cancel')) = (order_id IS NOT NULL)),
    CHECK ((work IN ('ask', 'cancel')) = (revision IS NULL))
);

INSERT INTO steps_researched (
    number, id, errand, person, work, order_id, revision, round, state, tries, due_at, trouble, version
)
SELECT number, id, errand, person, work, order_id, revision, round, state, tries, due_at, trouble, version
FROM steps;

DROP TABLE steps;
ALTER TABLE steps_researched RENAME TO steps;
CREATE INDEX steps_open ON steps (number) WHERE state IN ('due', 'underway');

COMMIT;

PRAGMA foreign_keys = ON;
