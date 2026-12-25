-- what each shopper is still to take, by the number Telegram gave it
CREATE TABLE updates (
    shopper TEXT NOT NULL,
    id INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (shopper, id)
);

-- the newest update taken from Telegram
CREATE TABLE cursor (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    taken INTEGER NOT NULL
);

-- whose part of a chat a message is: one shopper sent it, or it was sent to one shopper only
CREATE TABLE messages (
    chat INTEGER NOT NULL,
    number INTEGER NOT NULL,
    shopper TEXT NOT NULL,
    PRIMARY KEY (chat, number)
);
