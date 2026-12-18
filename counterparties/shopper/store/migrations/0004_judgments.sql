-- whether an item suits a request, with the newest sighting of it: one row for each item found for each request
CREATE TABLE judgments (
    number INTEGER PRIMARY KEY,
    request TEXT NOT NULL,
    item TEXT NOT NULL,
    -- the newest sighting: where the broker has its finding, and when its log took it, in milliseconds
    seen_order TEXT NOT NULL,
    seen_slot INTEGER NOT NULL,
    seen_at INTEGER NOT NULL,
    title TEXT NOT NULL,
    url TEXT,
    text TEXT NOT NULL,
    reading TEXT NOT NULL CHECK (reading IN ('waiting', 'done')),
    -- the judge's verdict, and the sighting it was formed on
    ruling TEXT CHECK (ruling IN ('fits', 'misses', 'repeats')),
    repeats TEXT,
    reason TEXT,
    change TEXT,
    recognized_by TEXT,
    judged_revision INTEGER,
    judged_order TEXT,
    judged_slot INTEGER,
    judged_text TEXT,
    mark TEXT CHECK (mark IN ('liked', 'disliked')),
    showing TEXT NOT NULL CHECK (showing IN ('never', 'due', 'shown', 'due_again')),
    version INTEGER NOT NULL,
    UNIQUE (request, item)
);

CREATE INDEX judgments_to_read ON judgments (seen_at, number) WHERE reading = 'waiting';
CREATE INDEX judgments_to_show ON judgments (seen_at, number) WHERE showing IN ('due', 'due_again');

-- the items shown to each person, each by the number of its message in their chat
CREATE TABLE cards (
    person INTEGER NOT NULL,
    number INTEGER NOT NULL,
    request TEXT NOT NULL,
    item TEXT NOT NULL,
    title TEXT NOT NULL,
    reason TEXT NOT NULL,
    change TEXT,
    url TEXT,
    PRIMARY KEY (person, number)
);

-- how far the shopper has read the broker's log: one row, or none before it first reads
CREATE TABLE log_cursor (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    after INTEGER NOT NULL,
    log_id TEXT NOT NULL
);

ALTER TABLE messages ADD COLUMN replying_to INTEGER;

-- an answer the chat refuses for good is given up, which a check in place can't be changed to allow
CREATE TABLE answers_with_refused (
    person INTEGER NOT NULL,
    answering INTEGER NOT NULL,
    text TEXT NOT NULL,
    delivery TEXT NOT NULL CHECK (delivery IN ('unsent', 'sent', 'refused')),
    PRIMARY KEY (person, answering)
);

INSERT INTO answers_with_refused (person, answering, text, delivery)
SELECT person, answering, text, delivery FROM answers;

DROP TABLE answers;
ALTER TABLE answers_with_refused RENAME TO answers;
