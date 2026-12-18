-- the bot whose chats the store keeps: each bot numbers its chats' messages from 1, so another bot's would clash
CREATE TABLE bot (
    id INTEGER NOT NULL
);

-- what people wrote to the shopper, each message kept once by its chat and number
CREATE TABLE messages (
    person INTEGER NOT NULL,
    number INTEGER NOT NULL,
    text   TEXT NOT NULL,
    state  TEXT NOT NULL CHECK (state IN ('waiting', 'answered')),
    PRIMARY KEY (person, number)
);
