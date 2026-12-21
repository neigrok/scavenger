-- no-transaction
-- a report wakes the chat agent, which reads it as a tool's result rather than as a person's words
ALTER TABLE notices ADD COLUMN kind TEXT NOT NULL DEFAULT 'words' CHECK (kind IN ('words', 'task_report'));
ALTER TABLE notices ADD COLUMN task TEXT;

-- an answer may come to a task's report without a new message from the person: answers are kept by their own id
PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE answers_separate (
    kept INTEGER PRIMARY KEY,
    person INTEGER NOT NULL,
    answering_bot INTEGER NOT NULL,
    answering INTEGER NOT NULL,
    text TEXT NOT NULL,
    reaction TEXT,
    delivery TEXT NOT NULL CHECK (delivery IN ('unsent', 'sent', 'refused')),
    sent_by INTEGER,
    sent_as INTEGER,
    CHECK ((sent_by IS NULL) = (sent_as IS NULL))
);

INSERT INTO answers_separate (person, answering_bot, answering, text, reaction, delivery, sent_by, sent_as)
SELECT person, answering_bot, answering, text, reaction, delivery, sent_by, sent_as FROM answers ORDER BY kept;

DROP TABLE answers;
ALTER TABLE answers_separate RENAME TO answers;
CREATE INDEX answers_by_person ON answers (person, kept);

-- a live message shows how a task goes too, so it is no longer owned by an errand alone
CREATE TABLE live_messages_any (
    kept INTEGER PRIMARY KEY,
    errand TEXT NOT NULL UNIQUE,
    bot INTEGER NOT NULL,
    person INTEGER NOT NULL,
    message INTEGER NOT NULL,
    is_settled INTEGER NOT NULL CHECK (is_settled IN (0, 1))
);

INSERT INTO live_messages_any (errand, bot, person, message, is_settled)
SELECT errand, bot, person, message, is_settled FROM live_messages ORDER BY kept;

DROP TABLE live_messages;
ALTER TABLE live_messages_any RENAME TO live_messages;
CREATE INDEX live_messages_by_message ON live_messages (bot, person, message);
CREATE INDEX live_messages_by_person ON live_messages (person, kept);

COMMIT;

PRAGMA foreign_keys = ON;

-- one thing to find out or to buy, worked in the background by an agent of its own until it reports
CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    person INTEGER NOT NULL,
    title TEXT NOT NULL,
    brief TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('working', 'waiting', 'reported', 'stopped', 'failed')),
    plan TEXT NOT NULL,
    asked_bot INTEGER NOT NULL,
    asked_person INTEGER NOT NULL,
    asked_number INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    version INTEGER NOT NULL
);

CREATE INDEX tasks_by_person ON tasks (person);

-- one order a task placed at the broker: what was sought, its sources, when placed and when over
CREATE TABLE searches (
    order_id TEXT PRIMARY KEY,
    task TEXT NOT NULL REFERENCES tasks (id),
    sought TEXT NOT NULL,
    sources TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('due', 'open', 'closed', 'failed')),
    placed_at INTEGER NOT NULL,
    over_at INTEGER,
    version INTEGER NOT NULL
);

CREATE INDEX searches_by_task ON searches (task, placed_at);
CREATE INDEX searches_open ON searches (order_id) WHERE state IN ('due', 'open');

-- one thing on offer that a task's searches found, numbered within the task
CREATE TABLE listings (
    task TEXT NOT NULL REFERENCES tasks (id),
    number INTEGER NOT NULL,
    item_key TEXT NOT NULL,
    counterparty TEXT NOT NULL,
    order_id TEXT NOT NULL,
    slot INTEGER NOT NULL,
    title TEXT NOT NULL,
    url TEXT,
    mark TEXT CHECK (mark IN ('liked', 'disliked')),
    PRIMARY KEY (task, number),
    UNIQUE (task, item_key)
);

-- what a task reported to the chat agent, words or picks, kept as JSON
CREATE TABLE reports (
    task TEXT NOT NULL REFERENCES tasks (id),
    number INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (task, number)
);
