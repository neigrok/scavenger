-- the old searches end here with all they found: errands take their place, and the chats stay
DROP TABLE cards;
DROP TABLE judgments;
DROP TABLE requests;

-- which message of the chat an answer became, for those sent from now on
ALTER TABLE answers ADD COLUMN sent_as INTEGER;

-- what each person is after, in the order they started it, and how far it is; times are in milliseconds
CREATE TABLE errands (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    person INTEGER NOT NULL,
    -- the goal, the searches, and what the stage goes on with are read by the errand alone, so they are JSON
    goal TEXT NOT NULL,
    searches TEXT NOT NULL,
    stage TEXT NOT NULL CHECK (
        stage IN ('searching', 'sifting', 'comparing', 'answering', 'answered', 'stopped')
    ),
    shortlist TEXT,
    ending TEXT,
    wakes_at INTEGER,
    started_at INTEGER NOT NULL,
    version INTEGER NOT NULL
);

CREATE INDEX errands_by_person ON errands (person, number);
CREATE INDEX errands_waking ON errands (wakes_at) WHERE wakes_at IS NOT NULL;

-- each thing found for an errand, once, by its newest find
CREATE TABLE candidates (
    errand TEXT NOT NULL REFERENCES errands (id),
    number INTEGER NOT NULL,
    item TEXT NOT NULL,
    finder TEXT NOT NULL,
    found_order TEXT NOT NULL,
    found_slot INTEGER NOT NULL,
    title TEXT NOT NULL,
    url TEXT,
    -- every order it was found on, as a JSON list
    orders TEXT NOT NULL,
    mark TEXT CHECK (mark IN ('liked', 'disliked')),
    PRIMARY KEY (errand, number),
    UNIQUE (errand, item)
);

-- what errands need done outside themselves: what is underway, since when, and what failed and why
CREATE TABLE steps (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    errand TEXT NOT NULL REFERENCES errands (id),
    person INTEGER NOT NULL,
    work TEXT NOT NULL CHECK (work IN ('ask', 'cancel', 'sift', 'compare', 'answer')),
    -- an ask and a cancel are for an order, the others for a revision of the goal
    order_id TEXT,
    revision INTEGER,
    state TEXT NOT NULL CHECK (state IN ('due', 'underway', 'done', 'failed')),
    tries INTEGER NOT NULL,
    -- for a step underway, when it was claimed
    due_at INTEGER NOT NULL,
    trouble TEXT,
    version INTEGER NOT NULL,
    CHECK ((work IN ('ask', 'cancel')) = (order_id IS NOT NULL)),
    CHECK ((work IN ('ask', 'cancel')) = (revision IS NULL))
);

CREATE INDEX steps_open ON steps (number) WHERE state IN ('due', 'underway');

-- the messages that showed a person some of an errand's candidates, whose numbers are a JSON list
CREATE TABLE showings (
    person INTEGER NOT NULL,
    message INTEGER NOT NULL,
    errand TEXT NOT NULL REFERENCES errands (id),
    candidates TEXT NOT NULL,
    PRIMARY KEY (person, message)
);

-- the message that shows how an errand is going: one at a time for each
CREATE TABLE live_messages (
    errand TEXT PRIMARY KEY REFERENCES errands (id),
    person INTEGER NOT NULL,
    message INTEGER NOT NULL,
    is_settled INTEGER NOT NULL CHECK (is_settled IN (0, 1))
);

CREATE INDEX live_messages_by_person ON live_messages (person, message);
