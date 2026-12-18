-- the store keeps the chats of every bot the shopper talks through: each bot numbers its chats' messages from 1, so a
-- message is known by its bot as well, and the talk goes in the order kept. What was kept before is of the one bot the
-- store was kept for, and stays in the order of its numbers

-- what people wrote to the shopper
CREATE TABLE messages_of_bots (
    kept INTEGER PRIMARY KEY,
    bot INTEGER NOT NULL,
    person INTEGER NOT NULL,
    number INTEGER NOT NULL,
    text TEXT NOT NULL,
    -- the message of the same chat it replies to
    replying_to INTEGER,
    UNIQUE (bot, person, number)
);

INSERT INTO messages_of_bots (bot, person, number, text, replying_to)
SELECT (SELECT id FROM bot), person, number, text, replying_to
FROM messages
ORDER BY person, number;

DROP TABLE messages;
ALTER TABLE messages_of_bots RENAME TO messages;
CREATE INDEX messages_by_person ON messages (person, kept);

-- what the shopper answered: to the newest message it read, in the chat of one bot, and sent as a message of the bot
-- it went through, which is another one when the shopper changed bots in between
CREATE TABLE answers_of_bots (
    kept INTEGER PRIMARY KEY,
    person INTEGER NOT NULL,
    answering_bot INTEGER NOT NULL,
    answering INTEGER NOT NULL,
    text TEXT NOT NULL,
    delivery TEXT NOT NULL CHECK (delivery IN ('unsent', 'sent', 'refused')),
    sent_by INTEGER,
    sent_as INTEGER,
    UNIQUE (answering_bot, person, answering),
    CHECK ((sent_by IS NULL) = (sent_as IS NULL))
);

INSERT INTO answers_of_bots (person, answering_bot, answering, text, delivery, sent_by, sent_as)
SELECT
    person,
    (SELECT id FROM bot),
    answering,
    text,
    delivery,
    CASE WHEN sent_as IS NULL THEN NULL ELSE (SELECT id FROM bot) END,
    sent_as
FROM answers
ORDER BY person, answering;

DROP TABLE answers;
ALTER TABLE answers_of_bots RENAME TO answers;
CREATE INDEX answers_by_person ON answers (person, kept);

-- the messages that showed a person some of an errand's candidates, whose numbers are a JSON list
CREATE TABLE showings_of_bots (
    kept INTEGER PRIMARY KEY,
    bot INTEGER NOT NULL,
    person INTEGER NOT NULL,
    message INTEGER NOT NULL,
    errand TEXT NOT NULL REFERENCES errands (id),
    candidates TEXT NOT NULL,
    UNIQUE (bot, person, message)
);

INSERT INTO showings_of_bots (bot, person, message, errand, candidates)
SELECT (SELECT id FROM bot), person, message, errand, candidates
FROM showings
ORDER BY person, message;

DROP TABLE showings;
ALTER TABLE showings_of_bots RENAME TO showings;
CREATE INDEX showings_by_person ON showings (person, kept);

-- the message that shows how an errand is going, one at a time for each, in the order errands first got one; only the
-- bot that sent it can edit it
CREATE TABLE live_messages_of_bots (
    kept INTEGER PRIMARY KEY,
    errand TEXT NOT NULL UNIQUE REFERENCES errands (id),
    bot INTEGER NOT NULL,
    person INTEGER NOT NULL,
    message INTEGER NOT NULL,
    is_settled INTEGER NOT NULL CHECK (is_settled IN (0, 1))
);

INSERT INTO live_messages_of_bots (errand, bot, person, message, is_settled)
SELECT errand, (SELECT id FROM bot), person, message, is_settled
FROM live_messages
ORDER BY person, message;

DROP TABLE live_messages;
ALTER TABLE live_messages_of_bots RENAME TO live_messages;
CREATE INDEX live_messages_by_message ON live_messages (bot, person, message);
CREATE INDEX live_messages_by_person ON live_messages (person, kept);

DROP TABLE bot;
